# Boot, networking and Azure agent settings for a NixOS guest on an Azure
# Gen2 VM. Both base-disk.nix (in-place upgrades) and image.nix (measured
# images) use these settings. They come from the Lexe monorepo's
# nix/nixosModules/profiles/{azure-base,common}.nix. nixpkgs'
# virtualisation/azure-common.nix enables cloud-init, so use this module
# for the images that run only waagent.
{ lib, ... }:
{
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
      # State in memory, so that the agent reads nothing from the disk.
      # Its daemon runs the newest agent in `Lib.Dir` whenever the conf
      # has an `AutoUpdate.UpdateToLatestVersion` line, even `n`, and the
      # module always writes one.
      Lib.Dir = "/run/waagent";
      Pid.File = "/run/waagent.pid";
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
  # Accelerated Networking adds a VF that shares eth0's MAC. Let the
  # synthetic interface manage the VF.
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
