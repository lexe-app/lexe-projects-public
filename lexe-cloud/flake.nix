{
  description = "lexe.cloud: a confidential-VM host running one NixOS desktop container per tenant, with lexe.bot as its agent profile";

  # The Lexe monorepo's nixos-26.05 revision, so binary cache hits are shared.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/6f06d204d8f2d8761d9da78778745974a3216381";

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
            "google-chrome"
          ];
      };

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

      lexe-cloud-host = lib.nixosSystem {
        modules = [
          self.nixosModules.azure
          self.nixosModules.host
          self.nixosModules.hostd
          self.nixosModules.debug-access
          ./nix/hosts/lexe-cloud-host.nix
          pinRegistry
          {
            nixpkgs.pkgs = pkgs;
            lexe-cloud.tenantModule.imports = [
              self.nixosModules.tenant
              self.nixosModules.lexe-bot
              pinRegistry
            ];
          }
        ];
      };
    in
    {
      nixosModules = {
        lexe-bot = ./nix/modules/lexe-bot.nix;
        azure = ./nix/modules/azure.nix;
        debug-access = ./nix/modules/debug-access.nix;
        host = ./nix/modules/host.nix;
        hostd = ./nix/modules/hostd.nix;
        tenant = ./nix/modules/tenant.nix;
      };

      nixosConfigurations = { inherit lexe-cloud-host; };

      packages.${system} = import ./nix/pkgs { inherit pkgs; };

      checks.${system} = {
        lexe-cloud-host = lexe-cloud-host.config.system.build.toplevel;
        nixfmt = pkgs.runCommand "nixfmt-check" { } ''
          find ${./.} -name '*.nix' -exec ${lib.getExe pkgs.nixfmt} --check {} +
          touch $out
        '';
      };
    };
}
