# A host switched in place on a VM, such as the test host, uses the disk
# layout from Lexe's Azure base image
# (nix/nixosModules/profiles/azure-gen2-vm.nix in the Lexe monorepo).
# systemd-boot runs from the partition labelled ESP. The ext4 root,
# labelled nixos, grows to fill the disk at boot. The measured image
# (image.nix) has no mutable root.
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
