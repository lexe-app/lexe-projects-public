{
  description = "lexe.cloud: a confidential-VM host running one NixOS container per desktop, with lexe.bot as its agent profile";

  # nixos-26.11, at its head of 2026-12-20.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/1fbe61b5b2777efca71359c92e61e1a638760997";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      inherit (nixpkgs) lib;

      pkgs = import nixpkgs {
        inherit system;
        config.allowUnfreePredicate =
          pkg:
          builtins.elem (lib.getName pkg) [
            "claude-code"
          ];
      };
      # The site and its verifier (`nix/pkgs/site.nix`). The control plane
      # builds the site it serves with this nixpkgs too, from this flake's
      # lock, so that the site built here is the one served.
      sitePkgs = import ./nix/pkgs/site.nix { inherit pkgs; };

      # Points the `nixpkgs` flake registry entry at this revision without
      # shipping its source, so `nix shell nixpkgs#foo` hits the same cache.
      pinRegistry = {
        nix.registry.nixpkgs.to = {
          type = "github";
          owner = "NixOS";
          repo = "nixpkgs";
          inherit (nixpkgs) rev;
        };
      };

      # Each environment's release log: its name, and the client policy that
      # its images' KMS trusts hosts by. An image trusts one log, so
      # each environment has its own build of a release. One whose policy is
      # not committed yet has no outputs.
      logs = lib.filterAttrs (_: log: builtins.pathExists log.policy) {
        staging = {
          name = "staging.lexe.cloud/releases";
          policy = ./nix/hosts/staging-log-policy.json;
        };
        prod = {
          name = "app.lexe.cloud/releases";
          policy = ./nix/hosts/prod-log-policy.json;
        };
      };

      # The host on an unspecified disk, its KMS trusting `env`'s
      # log: Azure boot and networking, the container host and its daemon, and
      # the test host's containers.
      hostModules = env: [
        self.nixosModules.azure
        self.nixosModules.lexebot
        self.nixosModules.host
        self.nixosModules.hostd
        ./nix/hosts/lexe-cloud-host.nix
        pinRegistry
        {
          nixpkgs.pkgs = pkgs;
          lexe-cloud.keyService.logPolicy = lib.importJSON logs.${env}.policy;
          lexe-cloud.tenantModule.imports = [
            self.nixosModules.tenant
            self.nixosModules.lexe-bot
            pinRegistry
          ];
        }
      ];

      # Cross-container isolation probes need peers. Only the test VMs
      # get these extra slots.
      testHostModules = hostModules "staging" ++ [
        {
          lexe-cloud.tenantSlots = {
            slot2.uidBase = 196608;
            slot3.uidBase = 262144;
            slot4.uidBase = 327680;
          };
        }
      ];

      # The test host `agentvm-nixos-cvm`, switched in place on Lexe's base
      # image. It has no user data, so its control token is a file.
      lexe-cloud-host = lib.nixosSystem {
        modules = hostModules "staging" ++ [
          self.nixosModules.base-disk
          self.nixosModules.debug-access
          { lexe-cloud.hostd.controlTokenFile = "/var/lib/lexe-cloud/control-token"; }
        ];
      };

      # `env`'s measured image and what is built from it. The debug variant
      # adds operator SSH and is otherwise the same system.
      mkImage =
        {
          env,
          debug ? false,
        }:
        let
          nixos = lib.nixosSystem {
            modules =
              hostModules env ++ [ self.nixosModules.image ] ++ lib.optional debug self.nixosModules.debug-access;
          };
          inherit (nixos.config.system) build;
          # The commit's date; a `path:` build has none.
          date =
            let
              d = self.lastModifiedDate or null;
            in
            if d == null then
              "unreleased"
            else
              "${builtins.substring 0 4 d}-${builtins.substring 4 2 d}-${builtins.substring 6 2 d}";
        in
        {
          inherit nixos;
          azure = build.azureImage;
          efi = build.uki;
          # The `ImageRelease` (core/src/release.rs): the UKI's hash and
          # predicted measurements, and the commit it was built from. The
          # release URL is filled in when a release is published. Also the
          # version the image claims, under which the release log records it.
          manifest =
            pkgs.runCommand "${nixos.config.image.baseName}-manifest.json" { nativeBuildInputs = [ pkgs.jq ]; }
              ''
                jq --arg revision ${self.rev or "dirty"} \
                  --arg version ${nixos.config.lexe-cloud.release.version} \
                  --arg date ${date} \
                  --argjson debug ${lib.boolToString debug} \
                  '{
                    version: $version,
                    image_id: ."uki-sha256",
                    revision: $revision,
                    release_date: $date,
                    release_url: "",
                    debug: $debug,
                    azure_cvm: ."azure-cvm"
                  }' ${build.measurements} > $out
              '';
        };
      # Staging's outputs keep the plain names that scripts and the runbook
      # use; another environment's take its name as a suffix, as the debug
      # image's take `-debug`. Debug images are staging's alone: no log
      # trusts them, and they are for tests.
      images = lib.mapAttrs (env: _: mkImage { inherit env; }) logs;
      image = images.staging;
      image-debug = mkImage {
        env = "staging";
        debug = true;
      };
      # `check-manifest <image> <manifest> <debug>`: the manifest is complete,
      # of that debug flag (true or false), and names the UKI on the ESP of
      # the image (`system.build.image`). The image check runs it, and so
      # does a release (`lexe-cloud/ops/release.sh`), of its own.
      checkManifest = pkgs.writeShellApplication {
        name = "check-manifest";
        runtimeInputs = [
          pkgs.coreutils
          pkgs.jq
          pkgs.mtools
        ];
        text = ''
          export MTOOLS_SKIP_CHECK=1
          check() {
            local image=$1 manifest=$2 debug=$3 esp
            esp=$(jq '.[] | select(.type == "esp") | .offset' "$image"/repart-output.json)
            mcopy -i "$(echo "$image"/*.raw)@@$esp" ::EFI/BOOT/BOOTX64.EFI uki.efi
            jq -e --arg id "$(sha256sum < uki.efi | cut -d ' ' -f 1)" --argjson debug "$debug" '
              .image_id == $id
              and .debug == $debug
              and (.version | length > 0)
              and (.revision | length > 0)
              and (.release_date | length > 0)
              and (.release_url | type == "string")
              and ([.azure_cvm | .pcr4, .pcr9, .pcr11] | all(test("^[0-9a-f]{64}$")))
            ' "$manifest"
            rm uki.efi
          }
          # For uki.efi, wherever this runs.
          tmp=$(mktemp -d)
          trap 'rm -r "$tmp"' EXIT
          cd "$tmp"
          check "$@"
        '';
      };
      suffix = env: lib.optionalString (env != "staging") "-${env}";
    in
    {
      nixosModules = {
        lexe-bot = ./nix/modules/lexe-bot.nix;
        azure = ./nix/modules/azure.nix;
        lexebot = ./nix/modules/lexebot.nix;
        base-disk = ./nix/modules/base-disk.nix;
        debug-access = ./nix/modules/debug-access.nix;
        host = ./nix/modules/host.nix;
        hostd = ./nix/modules/hostd.nix;
        image = ./nix/modules/image.nix;
        tenant = ./nix/modules/tenant.nix;
      };

      nixosConfigurations = {
        inherit lexe-cloud-host;
        lexe-cloud-image-debug = image-debug.nixos;
      }
      // lib.mapAttrs' (env: image: lib.nameValuePair "lexe-cloud-image${suffix env}" image.nixos) images;

      packages.${system} =
        import ./nix/pkgs { inherit pkgs; }
        // {
          check-manifest = checkManifest;
          image-azure-debug = image-debug.azure;
          image-efi-debug = image-debug.efi;
          manifest-debug = image-debug.manifest;
          inherit (sitePkgs) lexe-cloud-wasm;
        }
        // lib.concatMapAttrs (env: image: {
          "image-azure${suffix env}" = image.azure;
          "image-efi${suffix env}" = image.efi;
          "manifest${suffix env}" = image.manifest;
        }) images
        # Each environment's site, trusting hosts by its log.
        // lib.concatMapAttrs (env: log: {
          "lexe-cloud-frontend${suffix env}" = sitePkgs.lexe-cloud-frontend.override {
            logPolicy = log.policy;
          };
        }) logs;
      # The CLI alone, `lexe-cloud`, for a Mac with Apple silicon, built as
      # Linux's `lexe-cloud-client` is.
      packages.aarch64-darwin.lexe-cloud =
        nixpkgs.legacyPackages.aarch64-darwin.callPackage ./nix/pkgs/lexe-cloud-client
          { };

      checks.${system} = {
        lexe-cloud-host = lexe-cloud-host.config.system.build.toplevel;
        # Check the generated units and hostd configuration for a sample
        # container service. The VM test runs two container slots and two
        # service-only slots to check which containers each instance can
        # reach and how systemd isolates the instances.
        tenant-service =
          let
            host = lib.nixosSystem {
              modules = hostModules "staging" ++ [
                self.nixosModules.base-disk
                { lexe-cloud.tenantServices.sample.command = "${pkgs.coreutils}/bin/sleep infinity"; }
              ];
            };
            # As systemd reads them: each drop-in in its unit's `.d`.
            units = host.config.environment.etc."systemd/system".source;
            running = pkgs.testers.runNixOSTest (
              import ./nix/tests/tenant-service.nix { hostModule = self.nixosModules.host; }
            );
            # A service whose instances' user names would be too long.
            tooLong = lib.nixosSystem {
              modules = hostModules "staging" ++ [
                self.nixosModules.base-disk
                { lexe-cloud.tenantServices.${lib.strings.replicate 21 "a"}.command = "true"; }
              ];
            };
            refused = lib.any (
              a: !a.assertion && lib.hasInfix "is not a user name" a.message
            ) tooLong.config.assertions;
            # A container slot with a service-only slot's name.
            clash = lib.nixosSystem {
              modules = hostModules "staging" ++ [
                self.nixosModules.base-disk
                { lexe-cloud.tenantSlots.service1.uidBase = 393216; }
              ];
            };
            clashRefused = lib.any (
              a: !a.assertion && lib.hasInfix "a service-only slot's name" a.message
            ) clash.config.assertions;
          in
          assert lib.assertMsg refused "host.nix accepts too long a service user name";
          assert lib.assertMsg clashRefused "host.nix accepts a container slot named service1";
          pkgs.runCommand "lexe-cloud-tenant-service-check" { } ''
            template=${units}/lexe-cloud-service-sample@.service
            for line in DynamicUser=true ProtectSystem=strict ProtectHome=true \
              PrivateTmp=true PrivateDevices=true NoNewPrivileges=true \
              MemoryMax=512M CPUQuota=50% TasksMax=256 \
              'IPAddressDeny=10.0.0.0/8' 'IPAddressDeny=169.254.0.0/16' \
              'IPAddressDeny=168.63.129.16/32' 'IPAddressDeny=localhost' \
              'IPAddressDeny=fe80::/10' \
              'User=lexe-sample_%i' 'Group=lexe-sample_%i' PrivatePIDs=true \
              'LoadCredential=secret:/run/lexe-cloud/services/%i/sample/secret' \
              'LoadCredential=config:/run/lexe-cloud/services/%i/sample/config' \
              'EnvironmentFile=/run/lexe-cloud/services/%i/sample/env' \
              'BindsTo=lexe-cloud-hostd.service' 'After=lexe-cloud-hostd.service' \
              'TemporaryFileSystem=/run' 'TemporaryFileSystem=/nix/var' \
              'BindReadOnlyPaths=/run/nscd/socket' PrivateIPC=true \
              ProtectControlGroups=strict SocketBindDeny=any; do
              grep -qxF "$line" "$template" || { echo "Not in the template: $line"; exit 1; }
            done
            grep -qF 'LEXE_CLOUD_SLOT=%i' "$template"
            # Its command runs in Landlock's scopes.
            grep -qE '^ExecStart=/nix/store/[a-z0-9]+-lexe-cloud-hostd-[^/]+/bin/lexe-cloud-scope /nix/store/[a-z0-9]+-coreutils-[^/]+/bin/sleep infinity$' "$template"
            # The only host socket it sees is nscd's.
            test "$(grep -c '^BindReadOnlyPaths=' "$template")" = 1
            ! grep -q '^BindPaths=' "$template"

            slot1=${units}/lexe-cloud-service-sample@slot1.service.d/overrides.conf
            grep -qxF 'IPAddressAllow=10.231.2.2/32' "$slot1"
            grep -qF 'LEXE_CLOUD_TENANT_ADDR=10.231.2.2' "$slot1"
            # A drop-in, which the template's instance reads, not a unit in
            # its place.
            test ! -e ${units}/lexe-cloud-service-sample@slot1.service
            # A service-only slot's instance is the template's alone.
            test ! -e ${units}/lexe-cloud-service-sample@service1.service.d

            hostd=${units}/lexe-cloud-hostd.service
            grep -qF -- '--slot slot1' "$hostd"
            test "$(grep -oF -- '--slot ' "$hostd" | wc -l)" = 1
            grep -qF -- '--service sample' "$hostd"
            # The host config's service-only slots, which only lexe-bot's
            # homes take.
            grep -qF -- '--service-only-slot service13' "$hostd"
            ! grep -qF -- '--service-only-slot service14' "$hostd"
            grep -qF -- '--service-only-service lexe-bot' "$hostd"
            ! grep -qF -- '--service-only-service sample' "$hostd"
            test -e ${running}
            touch $out
          '';
        # lexe.bot's home (`nix/modules/lexebot.nix`): the image's units as
        # built, and on a VM (`nix/tests/lexebot-network.nix`) what listens
        # on a host and who reaches it and a container's tool server, that
        # hostd answers no loopback peer, that a home starts once the
        # provider proxy listens, and that its restart reset reaches systemd.
        lexebot =
          let
            units = image.nixos.config.environment.etc."systemd/system".source;
            tenant = image.nixos.config.containers.slot1.config;
            tenantUnits = tenant.environment.etc."systemd/system".source;
            running = pkgs.testers.runNixOSTest (
              import ./nix/tests/lexebot-network.nix { hostModules = testHostModules; }
            );
          in
          pkgs.runCommand "lexe-cloud-lexebot-check" { } ''
            has() {
              grep -qxF "$2" "$1" || { echo "Not in $1: $2"; exit 1; }
            }
            # A setting whose value is a space-separated list, as `After=`.
            lists() {
              sed -n "s/^$2=//p" "$1" | tr ' ' '\n' | grep -qxF "$3" ||
                { echo "Not in $1's $2=: $3"; exit 1; }
            }
            unlisted() {
              ! sed -n "s/^$2=//p" "$1" | tr ' ' '\n' | grep -qxF "$3" ||
                { echo "In $1's $2=: $3"; exit 1; }
            }
            service=${units}/lexe-cloud-service-lexe-bot@.service
            grep -qE '^ExecStart=/nix/store/[a-z0-9]+-lexe-cloud-hostd-[^/]+/bin/lexe-cloud-scope /nix/store/[a-z0-9]+-lexebot-[^/]+/bin/lexebot run$' "$service"
            has "$service" IPAddressAllow=127.0.0.1/32
            has "$service" IPAddressDeny=localhost
            has "$service" IPAddressDeny=10.0.0.0/8
            # Of the host's path sockets, it sees nscd's and systemd's notify
            # socket alone.
            has "$service" BindReadOnlyPaths=/run/nscd/socket
            has "$service" BindReadOnlyPaths=/run/systemd/notify
            test "$(grep -c '^BindReadOnlyPaths=' "$service")" = 2
            lists "$service" Wants lexe-bot-provider-proxy.service
            lists "$service" After lexe-bot-provider-proxy.service
            # It reaches the search proxy, and never waits for it.
            has "$service" 'Environment="LEXE_BOT_SEARCH_URL=http://127.0.0.1:7446/mcp"'
            unlisted "$service" Wants lexe-bot-search-proxy.service
            unlisted "$service" After lexe-bot-search-proxy.service
            grep -qF -- '--service lexe-bot' ${units}/lexe-cloud-hostd.service
            grep -qF -- '--service-only-service lexe-bot' ${units}/lexe-cloud-hostd.service

            proxy=${units}/lexe-bot-provider-proxy.service
            grep -qF -- '--bind 127.0.0.1 --port 7445' "$proxy"
            for line in DynamicUser=true ProtectSystem=strict ProtectHome=true \
              IPAddressDeny=10.0.0.0/8 IPAddressDeny=169.254.0.0/16; do
              has "$proxy" "$line"
            done
            # It counts as started once its port answers, or after 30 s.
            listening=$(sed -n 's/^ExecStartPost=//p' "$proxy")
            grep -qF /dev/tcp/127.0.0.1/7445 "$listening"
            grep -qE '/bin/timeout 30 ' "$listening"

            search=${units}/lexe-bot-search-proxy.service
            grep -qF -- '--bind 127.0.0.1 --port 7446 --host websearch.tinfoil.sh --repo tinfoilsh/confidential-websearch' "$search"
            # It doesn't wait for its port, and is otherwise the provider
            # proxy's unit: the same sandbox and egress.
            if grep -q '^ExecStartPost=' "$search"; then
              echo "$search waits for its port"
              exit 1
            fi
            diff <(grep -vE '^(Description|ExecStart|ExecStartPost)=' "$proxy") \
              <(grep -vE '^(Description|ExecStart)=' "$search")

            computer=${tenantUnits}/lexebot-computer.service
            has "$computer" User=agent
            has "$computer" Restart=always
            has "$computer" WorkingDirectory=/home/agent
            test -e ${running}
            touch $out
          '';
        # A container boots in a slot as hostd starts it, on a VM
        # (`nix/tests/tenant-boot.nix`).
        tenant-boot = pkgs.testers.runNixOSTest (
          import ./nix/tests/tenant-boot.nix { hostModules = testHostModules; }
        );
        # Run `egress-probes.sh` against containers on a VM with simulated
        # internet and cloud endpoints.
        tenant-egress = pkgs.testers.runNixOSTest (
          import ./nix/tests/tenant-egress.nix { hostModules = testHostModules; }
        );
        # Check kernel restrictions and isolation between containers on a VM.
        tenant-isolation = pkgs.testers.runNixOSTest (
          import ./nix/tests/tenant-isolation.nix { hostModules = testHostModules; }
        );
        admission = pkgs.testers.runNixOSTest (
          import ./nix/tests/admission.nix { hostModules = hostModules "staging"; }
        );
        # The image's /var is new at each boot, the Azure agent runs no agent
        # planted on its disk, and the live PCRs are those the manifest's
        # measurements predict, on a VM booted from the image's disk
        # (`nix/tests/fresh-var.nix`).
        fresh-var = pkgs.testers.runNixOSTest (
          import ./nix/tests/fresh-var.nix {
            azureModule = self.nixosModules.azure;
            imageModule = self.nixosModules.image;
          }
        );
        # The lexe.bot profile's three ports refuse what a web page could send
        # them, and serve a program as before, on a VM
        # (`nix/tests/lexe-bot-ports.nix`).
        lexe-bot-ports = pkgs.testers.runNixOSTest (
          import ./nix/tests/lexe-bot-ports.nix { lexeBotModule = self.nixosModules.lexe-bot; }
        );
        # The measured image's KMS holds at most 4,096 cached keys, for
        # 30 days each, and releases by its environment's log: each
        # environment's policy names that log, takes no debug image and no
        # floor, and has what a client needs, and its image bakes it in.
        key-service =
          let
            units = image.nixos.config.environment.etc."systemd/system".source;
            checkLog = env: log: ''
              check ${
                lib.escapeShellArgs [
                  log.name
                  "${log.policy}"
                  images.${env}.nixos.config.environment.etc."lexe-cloud/key-service.json".source
                ]
              }
            '';
          in
          pkgs.runCommand "lexe-cloud-key-service-check" { nativeBuildInputs = [ pkgs.jq ]; } ''
            hostd=${units}/lexe-cloud-hostd.service
            grep -qF -- '--key-service /etc/lexe-cloud/key-service.json' "$hostd"
            grep -qF -- '--max-deposits 4096' "$hostd"
            grep -qF -- '--deposit-days 30' "$hostd"

            # A log's name, its policy file, and the policy its image bakes in.
            check() {
              local name=$1 policy=$2 baked=$3
              jq -e --arg name "$name" '.log_name == $name
                and .allow_debug == false
                and .floor == null
                and ([.log_key, .release_key] | all(test("^[0-9a-f]{64}$")))
                and (.witness_keys | type == "array")
                and (.witness_threshold | type == "number")
                and .witness_threshold <= (.witness_keys | length)' "$policy"
              jq -e --slurpfile policy "$policy" \
                '.kind == "log" and del(.kind) == $policy[0]' "$baked"
            }
            ${lib.concatStrings (lib.mapAttrsToList checkLog logs)}
            touch $out
          '';
        # Both images build, and each manifest is complete and names the UKI
        # on its image's ESP (`check-manifest`).
        image =
          pkgs.runCommand "lexe-cloud-image-check"
            {
              nativeBuildInputs = [
                checkManifest
                pkgs.jq
              ];
            }
            ''
              check-manifest ${image.nixos.config.system.build.image} ${image.manifest} false
              check-manifest ${image-debug.nixos.config.system.build.image} ${image-debug.manifest} true
              test -s ${image.azure}/*.vhd -a -s ${image-debug.azure}/*.vhd

              # A debug image differs in PCR 4, not only in its flag.
              jq -e -n --slurpfile prod ${image.manifest} --slurpfile debug ${image-debug.manifest} \
                '$prod[0].azure_cvm.pcr4 != $debug[0].azure_cvm.pcr4'
              touch $out
            '';
        nixfmt = pkgs.runCommand "nixfmt-check" { } ''
          find ${./.} -name '*.nix' -exec ${lib.getExe pkgs.nixfmt} --check {} +
          touch $out
        '';
      };
    };
}
