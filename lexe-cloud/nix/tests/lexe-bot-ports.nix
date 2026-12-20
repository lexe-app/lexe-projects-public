# The lexe.bot profile's three ports, tinfoil-proxy's 3301, maple-proxy's
# 3302 and claude-code-router's 3456, refuse whatever a web page could send
# them and serve a program as before, on a VM with the profile and an `agent`
# user. Nothing leaves the VM, and its only keys are made up. A refusal is
# the guard's: a 403 with its fixed text, and no line in the program's
# journal. A served request gets the program's own answer: with no network,
# a 502 or 503, a 401 for want of a key, or a health line. And the `ccr` on
# the agent's PATH loads the router's guard.
{ lexeBotModule }:
{ lib, pkgs, ... }:
let
  lexePkgs = import ../pkgs { inherit pkgs; };

  # tinfoil-proxy verifies its enclave before it listens, which needs the
  # network. This build of the same source and patch skips that: its
  # upstream is a port where nothing listens, and it holds no verification,
  # so what answers is its guard and its own handlers.
  offlineTinfoilProxy = lexePkgs.tinfoil-proxy.overrideAttrs (old: {
    postPatch = (old.postPatch or "") + ''
      build='func buildUpstream(requestedEnclave string, requestedPin pin, config []byte, mode tinfoil.Transport, cacheSecret string) (*upstream, error) {'
      substituteInPlace proxy.go --replace-fail "$build" \
        "$build return &upstream{host: \"127.0.0.1:9\", transport: http.DefaultTransport}, nil"
    '';
    doCheck = false;
  });
in
{
  name = "lexe-cloud-lexe-bot-ports";
  # As `tenant-service.nix`: the checking host has no KVM.
  requiredFeatures.kvm = false;

  nodes.desktop = {
    imports = [ lexeBotModule ];
    users.groups.agent = { };
    users.users.agent = {
      isNormalUser = true;
      group = "agent";
    };
    systemd.services.tinfoil-proxy.serviceConfig.ExecStart = lib.mkForce (
      lib.getExe offlineTinfoilProxy
    );
    environment.systemPackages = [ pkgs.curl ];
  };

  testScript = ''
    import shlex

    REFUSAL = "not for web pages\n"
    SITE = "https://site.example"
    JSON = ["-H", "Content-Type: application/json", "--data", "{}"]
    # Each port's unit, and the paths a page would POST to and GET.
    PORTS = {
        3301: ("tinfoil-proxy", "/v1/chat/completions", "/verification-document"),
        3302: ("maple-proxy", "/v1/chat/completions", "/health"),
        3456: ("claude-code-router", "/v1/messages", "/health"),
    }
    failures = []


    def expect(port, what, path, flags, status, body):
        """curls `path` on `port` with `flags`, and notes a failure unless
        the answer is `status` with `body` in it."""
        url = f"http://127.0.0.1:{port}{path}"
        curl = ["curl", "-sS", "-m", "60", "-o", "/tmp/body", "-w", "%{http_code}"]
        # 000 if curl got no answer.
        got = int(desktop.execute(shlex.join([*curl, *flags, url]))[1])
        text = desktop.succeed("cat /tmp/body")
        print(f"{port} {what}: {got} {text!r}")
        if got != status or body not in text:
            failures.append(f"{port} {what}: {got} {text!r}, not {status} {body!r}")


    def journal_lines(unit):
        return int(desktop.succeed(f"journalctl -q -o cat -u {unit} | wc -l"))


    def loopback_hosts(port):
        return [f"127.0.0.1:{port}", f"localhost:{port}", f"[::1]:{port}"]


    start_all()
    # The router idles until the home has a Tinfoil key: a made-up one.
    desktop.succeed(
        "install -d -o agent -g agent /home/agent/env",
        "echo 'export TINFOIL_API_KEY=made-up-tinfoil-key' > /home/agent/env/sensitive.sh",
    )
    for port in PORTS:
        desktop.wait_for_open_port(port)

    # As a page would: each refused, with nothing written of it.
    for port, (unit, post, get) in PORTS.items():
        before = journal_lines(unit)
        text_post = ["-H", "Content-Type: text/plain", "--data", "{}"]
        page = {
            "a text/plain POST with Origin: null": (post, [*text_post, "-H", "Origin: null"]),
            "a POST from a site": (
                post,
                [*text_post, "-H", f"Origin: {SITE}", "-H", "Sec-Fetch-Site: cross-site"],
            ),
            "a GET with Sec-Fetch-Site alone": (get, ["-H", "Sec-Fetch-Site: cross-site"]),
            "a GET for another host": (get, ["-H", f"Host: example.org:{port}"]),
            "a preflight": (
                post,
                [
                    "-X", "OPTIONS",
                    "-H", f"Origin: {SITE}",
                    "-H", "Access-Control-Request-Method: POST",
                    "-H", "Access-Control-Request-Headers: content-type",
                ],
            ),
        }
        for what, (path, flags) in page.items():
            expect(port, what, path, flags, 403, REFUSAL)
        # What journald has yet to take in.
        desktop.sleep(1)
        written = journal_lines(unit) - before
        print(f"{port}: the refusals wrote {written} lines")
        if written:
            failures.append(f"{port}: the refusals wrote {written} lines")

    # As Claude Code, the router or curl would, at each of the loopback's
    # names: served as without the guard.
    for host in loopback_hosts(3301):
        expect(
            3301,
            f"a chat completion at {host}",
            "/v1/chat/completions",
            ["-H", f"Host: {host}", "-H", "Authorization: Bearer made-up-tinfoil-key", *JSON],
            502,
            "",
        )
    # With no verification, it isn't ready, and has no summary to give.
    expect(3301, "its health", "/healthz", [], 503, "verified upstream unavailable")
    expect(3301, "its verification", "/verification-document", [], 503, "verification unavailable")
    for host in loopback_hosts(3302):
        expect(3302, f"its health at {host}", "/health", ["-H", f"Host: {host}"], 200, '"ok"')
    expect(3302, "a chat completion without a key", "/v1/chat/completions", JSON, 401, "")
    for host in loopback_hosts(3456):
        expect(3456, f"its health at {host}", "/health", ["-H", f"Host: {host}"], 200, '"ok"')
    expect(3456, "a message without a key", "/v1/messages", JSON, 401, "APIKEY is missing")

    # maple-proxy reads no `.env`, as from its working directory, the home.
    desktop.succeed("echo MAPLE_API_KEY=made-up-maple-key > /home/agent/.env")
    desktop.systemctl("restart maple-proxy.service")
    desktop.wait_for_open_port(3302)
    expect(3302, "a chat completion without a key, by a .env", "/v1/chat/completions", JSON, 401, "")

    # The agent's `ccr`, however it is started, loads the guard: its wrapper
    # sets NODE_OPTIONS to the preload. Read, not run.
    ccr = desktop.succeed("su -l agent -c 'readlink -f $(command -v ccr)'").strip()
    guard = "${../modules/claude-code-router-guard.js}"
    sets = desktop.execute(f"grep -aqF NODE_OPTIONS {ccr} && grep -aqF {guard} {ccr}")[0] == 0
    print(f"the agent's ccr, {ccr}, sets the preload: {sets}")
    if not sets:
        failures.append(f"the agent's ccr, {ccr}, doesn't set NODE_OPTIONS to the preload")

    assert not failures, "\n".join(failures)
  '';
}
