# Exercise the image's single-slot hostd service, including its TPM device
# policy, in a VM. The UKI path and PCR reset are tested in fresh-var.nix.
{ hostModules }:
{ lib, pkgs, ... }:
{
  name = "lexe-cloud-admission";
  requiredFeatures.kvm = false;
  node.pkgsReadOnly = false;

  nodes.host = {
    imports = hostModules;
    virtualisation.tpm.enable = true;
    lexe-cloud.hostd.controlTokenFile = "/var/lib/lexe-cloud/control-token";
    environment.systemPackages = [ pkgs.curl ];
    systemd.services.lexe-bot-provider-proxy.serviceConfig.ExecStart =
      lib.mkForce "${pkgs.coreutils}/bin/sleep infinity";
    systemd.services.lexe-bot-search-proxy.serviceConfig.ExecStart =
      lib.mkForce "${pkgs.coreutils}/bin/sleep infinity";
  };

  testScript = ''
    import hashlib
    import json
    import shlex

    # No Azure IMDS in this VM. Use the test host's token file and
    # inspect the same registers directly instead of fetching a quote.
    base = "https://192.0.2.1:7443"
    auth = '-H "Authorization: Bearer $(cat /var/lib/lexe-cloud/control-token)"'
    desktop = {"mode": "desktop"}
    service = {"mode": "service_only"}
    wake = {
        "owner": "04" * 32,
        "container_id": "01" * 16,
        "instance_id": "02" * 16,
        "data_disk_id": "03" * 16,
    }


    def admit(body, expected=200):
        data = shlex.quote(json.dumps(body))
        status = host.succeed(
            f"curl -sk -o /dev/null -w '%{{http_code}}' {auth} --json {data} {base}/admission"
        )
        assert status == str(expected), (body, status)


    def recorded(index, event):
        digest = hashlib.sha256(event).digest()
        want = hashlib.sha256(bytes(32) + digest).hexdigest()
        live = host.succeed(f"tr A-F a-f < /sys/class/tpm/tpm0/pcr-sha256/{index}")
        assert live.strip() == want, (index, live, want)


    host.wait_for_unit("lexe-cloud-hostd.service")
    host.succeed("ip addr add 192.0.2.1/32 dev lo")
    for boot in range(2):
        if boot:
            host.succeed("systemctl restart lexe-cloud-hostd.service")
        host.wait_until_succeeds(f"curl -sfk {base}/health")
        if boot:
            admit(service, 409)
            admit({"reserve": dict(wake, owner="05" * 32)}, 409)
        else:
            admit({"reserve": wake}, 409)
        admit(desktop)
        admit(service, 409)
        admit({"reserve": wake})
        admit({"reserve": wake})
        recorded(8, b"lexe.cloud/host-role/v1/tenant")
        recorded(14, b"lexe.cloud/admission/v1/desktop")
        recorded(13, b"lexe.cloud/admission/v1/wake" + bytes.fromhex("".join(wake.values())))
  '';
}
