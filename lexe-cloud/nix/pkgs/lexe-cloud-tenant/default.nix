# `lexe-cloud-tenant` inspects and runs commands in the slots declared in
# `lexe-cloud.tenantSlots` (../../modules/host.nix). hostd starts and stops
# the containers.
{
  coreutils,
  systemd,
  writeShellApplication,
}:
writeShellApplication {
  name = "lexe-cloud-tenant";
  runtimeInputs = [
    coreutils
    systemd
  ];
  text = builtins.readFile ./lexe-cloud-tenant.sh;
}
