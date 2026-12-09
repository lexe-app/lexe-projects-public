# Two slots' instances of a container service at once, on a VM: each runs as a
# user of its own, in a PID namespace of its own, and neither sees, reads or
# signals the other. hostd is a stand-in; the test writes each instance's
# files where hostd does, and starts it as hostd does.
{ hostModule }:
{ pkgs, ... }:
let
  # Reports, from inside its unit, what it can do to its peer: the other
  # slot's instance, whose host PID and slot are its config.
  checker = pkgs.writeShellScript "lexe-cloud-service-checker" ''
    config=$CREDENTIALS_DIRECTORY/config
    peer=$(${pkgs.jq}/bin/jq -r .peer_pid "$config")
    peer_slot=$(${pkgs.jq}/bin/jq -r .peer_slot "$config")
    peer_credentials=/run/credentials/lexe-cloud-service-sample@$peer_slot.service
    can() { if "$@" >/dev/null 2>&1; then echo yes; else echo no; fi; }

    echo "uid $(id -u)"
    echo "pid $$"
    echo "reads own secret $(can cat "$CREDENTIALS_DIRECTORY/secret")"
    echo "sees peer $(can test -e "/proc/$peer")"
    echo "reads peer environ $(can cat "/proc/$peer/environ")"
    echo "reads peer secret $(can cat "/proc/$peer/root$peer_credentials/secret")"
    echo "reads peer secret at its path $(can cat "$peer_credentials/secret")"
    echo "signals peer $(can kill -0 "$peer")"
    echo checked
    exec sleep infinity
  '';
in
{
  name = "lexe-cloud-tenant-service";
  # The host the flake is checked on is a VM itself, without KVM, so QEMU
  # emulates.
  requiredFeatures.kvm = false;

  nodes.host = {
    imports = [ hostModule ];
    lexe-cloud.tenantSlots = {
      slot1.uidBase = 131072;
      slot2.uidBase = 196608;
    };
    lexe-cloud.tenantServices.sample.command = "${checker}";
    # hostd's stand-in, to which the services are bound.
    systemd.services.lexe-cloud-hostd = {
      wantedBy = [ "multi-user.target" ];
      serviceConfig.ExecStart = "${pkgs.coreutils}/bin/sleep infinity";
    };
    system.stateVersion = "26.05";
  };

  testScript = ''
    import json

    unit = "lexe-cloud-service-sample@{}".format


    def show(slot, prop):
        return host.succeed(f"systemctl show -p {prop} --value {unit(slot)}").strip()


    # Writes the slot's files as hostd does, (re)starts its instance, and
    # returns what it reported.
    def start(slot, peer_pid, peer_slot):
        files = f"/run/lexe-cloud/services/{slot}/sample"
        config = json.dumps({"peer_pid": peer_pid, "peer_slot": peer_slot})
        host.succeed(
            f"install -d -m 700 {files}",
            f"printf %s {'ab' * 32} > {files}/secret",
            f"printf %s '{config}' > {files}/config",
            f"echo LEXE_CLOUD_TENANT_ID={'0' * 32} > {files}/env",
            f"chmod 600 {files}/*",
            f"systemctl restart {unit(slot)}",
        )
        invocation = show(slot, "InvocationID")
        journal = f"journalctl _SYSTEMD_INVOCATION_ID={invocation} -o cat"
        host.wait_until_succeeds(f"{journal} | grep -qx checked")
        lines = host.succeed(journal).splitlines()
        return dict(line.rsplit(" ", 1) for line in lines if " " in line)


    host.wait_for_unit("lexe-cloud-hostd.service")

    # Each instance checks the other while both run: slot1 the running
    # slot2, then slot2, started again, the running slot1.
    start("slot2", 0, "slot1")
    slot1 = start("slot1", int(show("slot2", "MainPID")), "slot2")
    slot2 = start("slot2", int(show("slot1", "MainPID")), "slot1")

    with subtest("each instance has a user of its own"):
        assert show("slot1", "User") == "lexe-sample_slot1"
        assert show("slot2", "User") == "lexe-sample_slot2"
        assert slot1["uid"] != slot2["uid"], (slot1, slot2)

    with subtest("each is PID 1 of its own namespace"):
        assert slot1["pid"] == slot2["pid"] == "1", (slot1, slot2)

    with subtest("neither sees, reads or signals the other"):
        for report in (slot1, slot2):
            assert report["reads own secret"] == "yes", report
            for check in (
                "sees peer",
                "reads peer environ",
                "reads peer secret",
                "reads peer secret at its path",
                "signals peer",
            ):
                assert report[check] == "no", (check, report)

    with subtest("nor as its uid outside its namespaces"):
        uid1 = slot1["uid"]
        pid2 = show("slot2", "MainPID")
        as_uid1 = f"setpriv --reuid={uid1} --regid={uid1} --clear-groups"
        host.fail(f"{as_uid1} cat /proc/{pid2}/environ")
        host.fail(f"{as_uid1} cat /run/credentials/{unit('slot2')}.service/secret")
        host.fail(f"{as_uid1} kill -0 {pid2}")
  '';
}
