# The lexe.cloud host and its tenant slots: the system a host switched in
# place runs, and the one the measured image is built from.
{
  networking.hostName = "lexe-cloud-host";

  lexe-cloud = {
    release.version = "0.0.4";

    # Azure's wire server, also its recursive resolver, which tenants reach
    # only through the host's.
    tenantDeniedNetworks = [ "168.63.129.16/32" ];

    tenantSlots = {
      slot1.uidBase = 131072;
      slot2.uidBase = 196608;
      slot3.uidBase = 262144;
      slot4.uidBase = 327680;
    };
  };

  # Matches Lexe's base image, which this host is switched onto.
  system.stateVersion = "26.05";
}
