# The Azure TDX test host and its tenants: `agentvm-nixos-cvm`, and the
# measured image built from the same system.
{
  networking.hostName = "lexe-cloud-host";

  lexe-cloud = {
    # Azure's recursive resolver, which also serves as the wire server
    # (168.63.129.16): DNS only.
    tenantNameservers = [ "168.63.129.16" ];
    tenantDeniedNetworks = [ "168.63.129.16/32" ];

    tenants = {
      alice.uidBase = 131072;
      bob.uidBase = 196608;
      nicole.uidBase = 262144;
      philip.uidBase = 327680;
    };
  };

  # Matches Lexe's base image, which this host is switched onto.
  system.stateVersion = "26.05";
}
