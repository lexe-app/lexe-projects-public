# The image's /var and the Azure agent across reboots, on a VM booted
# through the UKI from a copy of the image's own disk, of the image's and
# Azure's modules alone. Checks that /var is plain dm-crypt with an ext4
# without a journal, and that a file written there is ciphertext on the
# partition; that an agent planted in waagent's old state directory,
# /var/lib/waagent, is not run, and that one planted in its state
# directory now is, so a run would show; that after a reboot /var has a
# new key and filesystem, and neither the file nor the planted agent is
# there or run; and that /var is made again after a power loss, and at
# each of ten cold boots more. A stand-in for Azure's wire server answers
# protocol detection alone, which is as far as the agent's daemon needs to
# get to choose an agent to run.
#
# Also checks, at the first boot and after a reboot, that the live PCR 4,
# 9 and 11 are those `measurements` predicts for the VM's UKI, as the
# manifest gives them for the image's; and that the ESP's boot-secret
# mixin is still 4 bytes, so systemd-stub has made no secret
# (`image.nix`).
{ azureModule, imageModule }:
{ lib, pkgs, ... }:
let
  # An agent's manifest, as the daemon reads it from the agent's directory:
  # its `enableCommand` is what the daemon runs, here one leaving a trace.
  manifest = builtins.toJSON [
    {
      name = "WALinuxAgent";
      version = "99.0.0.0";
      handlerManifest = {
        installCommand = "";
        uninstallCommand = "";
        updateCommand = "";
        enableCommand = "${pkgs.coreutils}/bin/touch /run/planted-agent-ran";
        disableCommand = "";
        rebootAfterInstall = false;
        reportHeartbeat = false;
      };
    }
  ];

  # The protocol versions the wire server speaks, and 404 for the rest.
  wireServer = pkgs.writers.writePython3 "lexe-cloud-wire-server" { } ''
    import http.server

    VERSIONS = (
        b'<?xml version="1.0" encoding="utf-8"?><Versions>'
        b"<Preferred><Version>2012-11-30</Version></Preferred>"
        b"<Supported><Version>2012-11-30</Version></Supported>"
        b"</Versions>"
    )


    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path != "/?comp=versions":
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Length", str(len(VERSIONS)))
            self.end_headers()
            self.wfile.write(VERSIONS)

        def do_POST(self):
            self.rfile.read(int(self.headers.get("Content-Length", 0)))
            self.send_error(404)


    address = ("168.63.129.16", 80)
    http.server.HTTPServer(address, Handler).serve_forever()
  '';
in
{
  name = "lexe-cloud-fresh-var";
  # As `tenant-service.nix`: the checking host has no KVM.
  requiredFeatures.kvm = false;

  nodes.machine = {
    imports = [
      azureModule
      imageModule
    ];

    # Boot the image's disk and nothing of the test VM's own: its default
    # filesystems would also drop `boot.initrd.luks.devices`.
    virtualisation = {
      directBoot.enable = false;
      mountHostNixStore = false;
      useDefaultFilesystems = false;
      fileSystems = lib.mkVMOverride { };
      useEFIBoot = true;
      # Firmware that measures into the TPM, as Azure's does.
      efi.OVMF = pkgs.OVMFFull;
      tpm.enable = true;
      memorySize = 2048;
    };
    # azure.nix and the test's network each give a default.
    networking.hostName = "machine";

    environment.systemPackages = [
      pkgs.cryptsetup
      pkgs.e2fsprogs
      pkgs.lvm2
    ];
    environment.etc."lexe-cloud-test/HandlerManifest.json".text = manifest;

    # The wire server at its Azure address, which the agent is told to use
    # rather than look for one in DHCP's options.
    systemd.services.lexe-cloud-wire-server = {
      before = [ "waagent.service" ];
      requiredBy = [ "waagent.service" ];
      serviceConfig = {
        ExecStartPre = "${pkgs.iproute2}/bin/ip address replace 168.63.129.16/32 dev lo";
        ExecStart = wireServer;
      };
    };
    services.waagent.settings.Protocol.EndpointDiscovery = "static";
  };

  testScript =
    { nodes, ... }:
    let
      inherit (nodes.machine.system.build) image measurements;
      inherit (nodes.machine.image) filePath;
    in
    # python
    ''
      import json
      import os
      import subprocess
      import tempfile
      import time

      # A copy-on-write disk over the image, with room for repart's /var.
      disk = tempfile.NamedTemporaryFile()
      subprocess.run(
          [
              "${nodes.machine.virtualisation.qemu.package}/bin/qemu-img",
              "create", "-f", "qcow2", "-F", "raw",
              "-b", "${image}/${filePath}", disk.name, "8G",
          ],
          check=True,
      )
      os.environ["NIX_DISK_IMAGE"] = disk.name

      manifest = "/etc/lexe-cloud-test/HandlerManifest.json"
      old_dir = "/var/lib/waagent/WALinuxAgent-99.0.0.0"
      new_dir = "/run/waagent/WALinuxAgent-99.0.0.0"
      trace = "/run/planted-agent-ran"
      agent_log = "/var/log/waagent.log"
      # The PCRs the manifest would give for this VM's UKI.
      predicted = json.load(open("${measurements}"))["azure-cvm"]


      def chosen_agent():
          """Restarts waagent; returns its daemon's line naming its agent."""
          machine.succeed(f"systemctl stop waagent; rm -f {agent_log}")
          machine.succeed("systemctl start waagent")
          return machine.wait_until_succeeds(
              f"grep -E 'is the most current agent|to be the latest agent' {agent_log}"
          )


      def var_identity():
          """The hash of /var's dm-crypt key, and its filesystem's UUID."""
          key = machine.succeed("dmsetup table --showkeys var | sha256sum")
          uuid = machine.succeed("blkid -s UUID -o value /dev/mapper/var")
          return key, uuid


      def check_var():
          machine.succeed("findmnt -n -o SOURCE /var | grep -x /dev/mapper/var")
          machine.succeed("cryptsetup status var | grep -E 'type: +PLAIN'")
          machine.fail("dumpe2fs -h /dev/mapper/var | grep -w has_journal")


      def check_pcrs():
          """The live PCR 4, 9 and 11 are those predicted, once PCR 11 is
          final, and the ESP's boot-secret mixin is still 4 bytes."""
          machine.wait_for_unit("lexe-cloud-measurements.service")
          for n in (4, 9, 11):
              want = predicted[f"pcr{n}"]
              live = machine.succeed(f"tr A-F a-f < /sys/class/tpm/tpm0/pcr-sha256/{n}")
              assert live.strip() == want, f"PCR {n} is {live.strip()}, predicted {want}"
          size = machine.succeed("stat -c %s /boot/loader/boot-secret-mixin").strip()
          assert size == "4", f"the ESP's boot-secret mixin is {size} bytes"


      def wait_for_var(bound):
          """Waits for this boot's initrd to mount /var, at most `bound` s."""
          deadline = time.monotonic() + bound
          while "Mounted /sysroot/var." not in machine.get_console_log():
              assert time.monotonic() < deadline, f"/var not mounted in {bound} s"
              time.sleep(1)


      machine.start(allow_reboot=True)
      machine.wait_for_unit("multi-user.target")

      with subtest("The live PCRs are those predicted"):
          check_pcrs()

      with subtest("/var is plain dm-crypt with a new ext4"):
          machine.fail("journalctl -b -o cat | grep -i 'ordering cycle'")
          check_var()
          before = var_identity()

      with subtest("What /var holds is ciphertext on the partition"):
          machine.succeed("echo lexe-cloud-marker > /var/marker && sync")
          block = machine.succeed(
              "debugfs -R 'bmap /marker 0' /dev/mapper/var 2>/dev/null"
          ).strip()
          read = f"dd bs=4096 skip={block} count=1 iflag=direct status=none"
          machine.succeed(f"{read} if=/dev/mapper/var | grep -aq lexe-cloud-marker")
          machine.fail(
              f"{read} if=/dev/disk/by-partlabel/var | grep -aq lexe-cloud-marker"
          )

      with subtest("An agent planted in waagent's old state directory is not run"):
          machine.succeed("test ! -e /var/lib/waagent")
          machine.succeed(f"mkdir -p {old_dir} && cp {manifest} {old_dir}/")
          line = chosen_agent()
          assert "is the most current agent" in line, line
          assert "99.0.0.0" not in line, line
          machine.fail(f"test -e {trace}")

      with subtest("One planted in its state directory now is, so a run shows"):
          machine.succeed(f"mkdir -p {new_dir} && cp {manifest} {new_dir}/")
          line = chosen_agent()
          assert "WALinuxAgent-99.0.0.0 to be the latest agent" in line, line
          machine.wait_for_file(trace)

      machine.reboot()
      machine.wait_for_unit("multi-user.target")

      with subtest("After a reboot, the live PCRs are those predicted"):
          check_pcrs()

      with subtest("After a reboot, /var is new and nothing planted is there"):
          check_var()
          key, uuid = var_identity()
          assert key != before[0] and uuid != before[1]
          for path in ["/var/marker", old_dir, new_dir]:
              machine.fail(f"test -e {path}")
          machine.wait_until_succeeds(f"grep 'is the most current agent' {agent_log}")
          machine.fail(f"test -e {trace}")

      with subtest("After a power loss, /var is made again"):
          machine.succeed("echo lexe-cloud-marker > /var/marker && sync")
          machine.crash()
          machine.start()
          machine.wait_for_unit("multi-user.target")
          check_var()
          machine.fail("test -e /var/marker")

      # Whether /var came up once turned on a race with udev, which boots
      # under emulation lost about one time in six. Ten cold boots more, each
      # only as far as /var's mount, would have caught it nine times in ten.
      with subtest("At each of ten cold boots more, /var is made"):
          for _ in range(10):
              machine.crash()
              machine.start()
              wait_for_var(300)
    '';
}
