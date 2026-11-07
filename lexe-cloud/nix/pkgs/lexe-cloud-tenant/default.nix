# `lexe-cloud-tenant`: operator verbs for the tenant slots declared in
# `lexe-cloud.tenantSlots` (see ../../modules/host.nix), replacing
# proto/tenant.sh. hostd starts and stops the tenants in them.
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
