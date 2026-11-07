# The disk layout of Lexe's Azure base image (the Lexe monorepo's
# nix/nixosModules/profiles/azure-gen2-vm.nix): systemd-boot on an ESP
# labelled ESP and an ext4 root labelled nixos that grows to fill the disk
# on boot. For a host that is switched in place onto a VM running that
# image, like the test host; the measured image (image.nix) has no mutable
# root.
{
  boot.loader = {
    systemd-boot = {
      enable = true;
      editor = false;
      configurationLimit = 3;
    };
    efi.canTouchEfiVariables = true;
    timeout = 0;
  };
  fileSystems = {
    "/boot" = {
      device = "/dev/disk/by-label/ESP";
      fsType = "vfat";
      # Keeps /boot/loader/random-seed private.
      options = [
        "fmask=0077"
        "dmask=0077"
      ];
    };
    "/" = {
      device = "/dev/disk/by-label/nixos";
      fsType = "ext4";
      autoResize = true;
    };
  };
  boot.growPartition = true;
}
