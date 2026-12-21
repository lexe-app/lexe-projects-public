# The host as a measured, read-only disk image. The firmware boots a UKI
# straight from the ESP's removable-media path, with no boot loader or
# shim. The system's /nix/store is an erofs partition under dm-verity, and
# its root hash is on the UKI's command line. So the UKI's Authenticode
# hash, which Azure's vTPM extends into PCR 4, pins the kernel, initrd,
# command line and every store path; PCR 9 and 11 follow from the same
# file.
#
# `/` is a tmpfs. `/var` is a partition systemd-repart creates in the
# disk's free space on first boot, encrypted under a key made at each boot
# and never stored, and formatted anew at each boot. So nothing written
# before a boot is read after it. Whoever controls the disk can still
# garble what a boot writes there, so nothing on it may be trusted.
#
# Builds, besides nixpkgs' `system.build.uki` and `system.build.image`
# (the raw disk): `system.build.azureImage`, the disk as a fixed VHD, and
# `system.build.measurements`, the UKI's hashes and predicted Azure PCRs.
{
  config,
  lib,
  modulesPath,
  pkgs,
  ...
}:
let
  lexePkgs = import ../pkgs { inherit pkgs; };
  inherit (config.image) baseName;
  inherit (config.image.repart.verityStore) partitionIds;

  uki = "${config.system.build.uki}/${config.system.boot.loader.ukiFile}";
  # Where the firmware looks when no boot entry names a loader.
  ukiPath = "/EFI/BOOT/BOOTX64.EFI";
  # The NvPCRs systemd defines (lib/nvpcr).
  nvpcrs = [
    "cryptsetup"
    "hardware"
    "login"
    "verity"
  ];
in
{
  imports = [
    "${modulesPath}/image/repart.nix"
    # No Nix, no switching, static users, a systemd initrd.
    "${modulesPath}/profiles/image-based-appliance.nix"
  ];

  system.image.id = "lexe-cloud";

  image.repart = {
    enable = true;
    verityStore = {
      enable = true;
      inherit ukiPath;
    };
    partitions = {
      ${partitionIds.esp} = {
        repartConfig = {
          Type = "esp";
          Format = "vfat";
          Label = "esp";
          SizeMinBytes = "256M";
        };
        # systemd-stub would pass Linux a per-machine secret in an initrd
        # of its own, which Linux measures into PCR 9, so PCR 9 could not
        # be predicted. While the ESP's mixin for the secret is shorter
        # than the secret, the stub neither makes nor passes one.
        contents."/loader/boot-secret-mixin".source = pkgs.writeText "boot-secret-mixin" "none";
      };
      # 4K blocks for the store and its hash tree, not the disk's 512-byte
      # sectors: libblkid does not recognise erofs with 512-byte blocks, and
      # udev then never marks /dev/mapper/usr ready. 4K also makes the hash
      # tree an eighth of the size.
      ${partitionIds.store}.repartConfig.FileSystemSectorSize = 4096;
      ${partitionIds.store-verity}.repartConfig.FileSystemSectorSize = 4096;
    };
    # Keep the store image independent of the builder's store: files that
    # store optimisation hardlinked would otherwise share an erofs inode
    # (nixpkgs#552280), and any xattrs would be copied.
    mkfsOptions.erofs = [
      "--hard-dereference"
      "-x-1"
    ];
    # nixpkgs runs `unshare --map-root-user fakeroot systemd-repart`, which
    # fails where unprivileged user namespaces are off (Ubuntu 24.04's
    # AppArmor default, Docker, GitHub Actions). Erofs, verity and vfat
    # partitions build under fakeroot alone (nixpkgs#507751), so skip the
    # namespace on every builder: this package comes first on the build's
    # PATH, and its `unshare` drops the flag.
    package = pkgs.symlinkJoin {
      name = "systemd-repart-no-userns";
      paths = [
        pkgs.buildPackages.systemd
        (pkgs.writeShellScriptBin "unshare" ''
          [ "$1" = --map-root-user ] || exit 1
          shift
          exec "$@"
        '')
      ];
    };
  };

  boot.loader.grub.enable = false;
  fileSystems."/" = {
    fsType = "tmpfs";
    options = [ "mode=0755" ];
  };
  # /usr is the read-only store image, so no /usr/bin/env.
  environment.usrbinenv = null;

  # Activation in Rust rather than Perl and bash, which spent 13 s of each
  # boot reading themselves from the store: nixos-init readies the system
  # in the initrd, /etc is an overlay of an erofs image built with the
  # system, and userborn makes the users.
  system.nixos-init.enable = true;
  system.etc.overlay.enable = true;
  services.userborn.enable = true;

  # The ESP only holds what the boot reads. Mounting it read-only here also
  # keeps systemd's GPT auto-generator from mounting it writable.
  fileSystems."/boot" = {
    device = "/dev/disk/by-partlabel/esp";
    fsType = "vfat";
    options = [
      "ro"
      "nodev"
      "noexec"
      "nosuid"
    ];
    noCheck = true;
  };
  # It refreshes systemd-boot's random seed on the ESP; there is no
  # systemd-boot, and the ESP is read-only.
  systemd.suppressedSystemUnits = [ "systemd-boot-random-seed.service" ];

  # /var takes the free space after the image when first created and grows
  # into space added to the disk later, so VMs get a larger OS disk than
  # the image.
  boot.initrd.systemd.repart.enable = true;
  # repart finds the disk through the store's verity device, so it must run
  # after /sysusr/usr is mounted. Upstream orders it after this target,
  # which NixOS's initrd leaves out.
  boot.initrd.systemd.additionalUpstreamUnits = [ "initrd-usr-fs.target" ];
  # No `Format=`: repart only makes and grows the partition.
  systemd.repart.partitions."30-var" = {
    Type = "linux-generic";
    Label = "var";
    SizeMinBytes = "4G";
  };

  # A new /var at each boot, so that nothing written before a boot is read
  # after it. Plain dm-crypt reads no header from the disk, and its key,
  # from the kernel's RNG, lives only in the device mapper's table.
  boot.initrd.luks.devices.var = {
    device = "/dev/disk/by-partlabel/var";
    keyFile = "/dev/urandom";
    crypttabExtraOpts = [
      "plain"
      "cipher=aes-xts-plain64"
      "size=512"
      "sector-size=4096"
    ];
  };
  # Under a new key the old blocks read as noise, and nothing parses them:
  # the mapping gets a new filesystem as it is made, as crypttab's `tmp=`
  # would. Mapped whole, once repart has made or grown the partition. No
  # journal and no inode-table zeroing, as for instance volumes: nothing on
  # /var outlives a crash, so nothing needs recovering after one.
  #
  # systemd takes a dm-crypt device as ready only once udev has found a
  # filesystem on it. udev probes the mapping as it is made, before the
  # format, and lets cryptsetup go before it watches the device for the
  # close that would have it probe again: a format that closed first left
  # the boot waiting for /var for good. So the format is followed by a
  # change event, waited for, whose probe comes after it. A lock on the
  # device would not order the two: udev takes none on device-mapper
  # devices.
  boot.initrd.systemd.storePaths = [ "${pkgs.e2fsprogs}/bin/mke2fs" ];
  boot.initrd.systemd.services."systemd-cryptsetup@var" = {
    overrideStrategy = "asDropin";
    after = [ "systemd-repart.service" ];
    serviceConfig.ExecStartPost = [
      "${pkgs.e2fsprogs}/bin/mke2fs -t ext4 -F -q -O ^has_journal -E lazy_itable_init=1,nodiscard /dev/mapper/var"
      "${config.boot.initrd.systemd.package}/bin/udevadm trigger --action=change --settle /dev/mapper/var"
    ];
  };
  # cryptsetup's generator has systemd wait for the mapping without end,
  # as it would for a passphrase. Past this bound, a boot whose /var has
  # not come says so on the console and fails, which azure.nix's
  # `boot.panic_on_fail` turns into a reboot.
  fileSystems."/var" = {
    device = "/dev/mapper/var";
    fsType = "ext4";
    options = [
      "noinit_itable"
      "x-systemd.device-timeout=5min"
    ];
    noCheck = true;
  };

  # systemd's boot phases go into PCR 11 too, so a quote also shows how far
  # the host has booted. Manifests predict PCR 11 after `ready`.
  boot.initrd.systemd.tpm2.pcrphases.enable = true;
  systemd.tpm2.pcrphases.enable = true;

  # systemd-tpm2-setup anchors each NvPCR systemd defines with a random
  # secret it keeps on /var, and measures the anchoring into PCR 9, which
  # would then differ per VM. Nothing here uses NvPCRs, so mask them all;
  # `measurements` fails if systemd ships one not listed here.
  environment.etc = lib.genAttrs (map (n: "nvpcr/${n}.nvpcr") nvpcrs) (_: {
    source = "/dev/null";
  });

  # A production image has no login at all; debug-access.nix adds one.
  users.allowNoPasswordLogin = true;

  # Extensions (`az vm run-command`) run whatever an Azure RBAC holder
  # sends, as root.
  services.waagent.settings.Extensions.Enabled = false;

  # Print the live measurements to the serial console, which Azure's boot
  # diagnostics log shows without a login. This is how a host without SSH
  # is compared with its manifest.
  systemd.services.lexe-cloud-measurements = {
    description = "Print the UKI's SHA-256 and PCR 4, 9 and 11";
    wantedBy = [ "multi-user.target" ];
    # PCR 11 is final once the `ready` phase is measured.
    after = [ "systemd-pcrphase.service" ];
    unitConfig.RequiresMountsFor = [ "/boot" ];
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
      StandardOutput = "journal+console";
    };
    script = ''
      echo "lexe-cloud: uki-sha256 $(sha256sum < /boot${ukiPath} | cut -d ' ' -f 1)"
      for pcr in 4 9 11; do
        echo "lexe-cloud: pcr$pcr $(tr A-F a-f < /sys/class/tpm/tpm0/pcr-sha256/$pcr)"
      done
    '';
  };

  system.build.measurements = pkgs.runCommand "${baseName}-measurements.json" { } ''
    for f in ${config.systemd.package}/lib/nvpcr/*.nvpcr; do
      if [ ! -L ${config.system.build.etc}/etc/nvpcr/"''${f##*/}" ]; then
        echo "NvPCR $f is not masked, so PCR 9 is unpredictable" >&2
        exit 1
      fi
    done
    ${lib.getExe lexePkgs.lexe-cloud-measure} ${uki} > $out
  '';

  # Azure takes fixed VHDs of a whole number of MiB. qemu-img stamps the
  # footer with the time and a random id; zero both so the VHD is as
  # reproducible as the raw image.
  system.build.azureImage =
    pkgs.runCommand "${baseName}-azure"
      {
        nativeBuildInputs = [
          pkgs.python3
          pkgs.qemu-utils
          pkgs.util-linux
        ];
      }
      ''
        install -m 644 ${config.system.build.image}/${config.image.fileName} disk.raw
        truncate --size=%1M disk.raw
        sfdisk --relocate gpt-bak-std disk.raw

        mkdir $out
        vhd=$out/${baseName}.vhd
        qemu-img convert -f raw -O vpc -o subformat=fixed,force_size disk.raw "$vhd"
        python3 - "$vhd" <<'EOF'
        import struct, sys
        with open(sys.argv[1], "r+b") as f:
            f.seek(-512, 2)
            footer = bytearray(f.read())
            assert footer[:8] == b"conectix"
            footer[24:28] = bytes(4)  # timestamp
            footer[64:68] = bytes(4)  # checksum
            footer[68:84] = bytes(16)  # unique id
            footer[64:68] = struct.pack(">I", ~sum(footer) & 0xFFFFFFFF)
            f.seek(-512, 2)
            f.write(footer)
        EOF
      '';
}
