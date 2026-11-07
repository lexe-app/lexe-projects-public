# The Azure TDX test host and its tenant slots: `agentvm-nixos-cvm`, and
# the measured image built from the same system.
{
  networking.hostName = "lexe-cloud-host";

  lexe-cloud = {
    # Azure's recursive resolver, which also serves as the wire server
    # (168.63.129.16): DNS only.
    tenantNameservers = [ "168.63.129.16" ];
    tenantDeniedNetworks = [ "168.63.129.16/32" ];

    tenantSlots = {
      slot1.uidBase = 131072;
      slot2.uidBase = 196608;
      slot3.uidBase = 262144;
      slot4.uidBase = 327680;
    };

    hostd.controlTokenFile = "/var/lib/lexe-cloud/control-token";
  };

  # Matches Lexe's base image, which this host is switched onto.
  system.stateVersion = "26.05";
}
