# `lexe-cloud-tenant`: runtime verbs for the tenants declared in
# `lexe-cloud.tenants` (see ../../modules/host.nix), replacing
# proto/tenant.sh. Creating and destroying tenants is a config change.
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
