# What a NixOS guest needs to boot and get networking on an Azure Gen2 VM,
# laid out to match Lexe's Azure base image, so a host built from this flake
# can be switched onto a VM that already runs that image. Mirrored from the
# Lexe monorepo's nix/nixosModules/profiles/{azure-base,azure-gen2-vm,common}.nix,
# keeping only what boot, networking and the Azure agent need. nixpkgs'
# own virtualisation/azure-common.nix is not used: it turns on cloud-init,
# which Lexe's image replaced with waagent alone.
{ lib, ... }:
{
  # Disk layout of Lexe's base image: an ESP labelled ESP and an ext4 root
  # labelled nixos that grows to fill the disk on boot.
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

  boot.kernelParams = [
    "panic=1"
    "boot.panic_on_fail"
    # Azure Serial Console.
    "console=ttyS0"
    "earlyprintk=ttyS0"
    # Azure root devices can be slow to appear.
    "rootdelay=300"
    # No systemd-generated sshd sockets, which would listen on AF_VSOCK,
    # reachable from the hypervisor.
    "systemd.ssh_auto=no"
    # Azure Boost VMs (v5 and later) need more than the default 30 s
    # under transient host storage latency.
    "nvme_core.io_timeout=240"
  ];
  boot.initrd.kernelModules = [
    "pci_hyperv"
    "nvme"
  ];
  virtualisation.hypervGuest.enable = true;

  # The Azure agent reports health to the fabric and serves
  # `az vm run-command`. Provisioning is off: NixOS owns users, keys and the
  # hostname. Run-command executes anything Azure RBAC holders send as root,
  # so a production confidential image must also turn off extensions.
  services.waagent = {
    enable = true;
    settings = {
      Provisioning.Agent = "disabled";
      Provisioning.Enable = false;
      ResourceDisk.Format = false;
      ResourceDisk.EnableSwap = false;
      OS.EnableRDMA = false;
    };
  };

  networking.useNetworkd = true;
  networking.usePredictableInterfaceNames = false;
  networking.hostName = lib.mkDefault "";
  # Accelerated Networking adds a VF that shares eth0's MAC; leave it to the
  # synthetic interface.
  systemd.network.networks."99-azure-unmanaged-devices" = {
    matchConfig.Driver = [
      "mana"
      "mlx4_en"
      "mlx4_core"
      "mlx5_core"
    ];
    linkConfig.Unmanaged = "yes";
  };

  # Azure drops idle TCP connections after 4 minutes.
  services.openssh.settings.ClientAliveInterval = 180;

  time.timeZone = "UTC";
}
