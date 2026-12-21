# The lexe.cloud host and its slots: the system a host switched in
# place runs, and the one the measured image is built from. The log its KMS
# trusts is its environment's, which the flake sets.
{ config, ... }:
{
  networking.hostName = "lexe-cloud-host";

  lexe-cloud = {
    release.version = "0.1.7-nightly.20261221.1";

    # Azure's wire server, also its recursive resolver, which containers reach
    # only through the host's.
    tenantDeniedNetworks = [ "168.63.129.16/32" ];

    tenantSlots = {
      slot1.uidBase = 131072;
      slot2.uidBase = 196608;
      slot3.uidBase = 262144;
      slot4.uidBase = 327680;
    };
    # Homes awake without their desktop, `lexebot` alone in each: as many as
    # fit an idle host's free memory at its 512M cap.
    serviceOnlySlots = 13;
  };

  # hostd labels each container service's secret with the service's name, so
  # renaming lexe.bot's would change every cloud home's secret.
  assertions = [
    {
      assertion = config.lexe-cloud.tenantServices ? lexe-bot;
      message = "lexe-cloud.tenantServices.lexe-bot must keep its name, which labels its homes' secrets";
    }
  ];

  # Matches Lexe's base image, which this host is switched onto.
  system.stateVersion = "26.05";
}
