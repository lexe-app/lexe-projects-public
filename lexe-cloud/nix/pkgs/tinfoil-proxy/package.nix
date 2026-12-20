# Vendored from github.com/MaxFangX/.dotfiles pkgs/tinfoil-proxy/ (6764588d,
# 2026-10-27). Both packages here build through it, each from its release's
# `source` and its `patch`: `default.nix` and `search.nix`.
#
# Tinfoil Proxy: a local, attestation-verifying proxy to Tinfoil's
# confidential inference enclaves. Exposes an OpenAI-compatible endpoint
# on 127.0.0.1:3301 and seals every request to the enclave serving the
# named model, so neither Tinfoil's gateway nor any other hop can read it.
#
# Built from source rather than the upstream release binary: the proxy is
# the one component that decides whether a connection is verified, so its
# provenance should be as good as the enclave's. Pinned to the commit of a
# release tag, as a tag can be moved.
{
  source,
  patch,
  passthru ? { },
}:
{
  buildGoModule,
  fetchFromGitHub,
  lib,
}:
let
  pinned = lib.importJSON source;
in
buildGoModule {
  pname = "tinfoil-proxy";
  inherit (pinned) version vendorHash;
  inherit passthru;

  src = fetchFromGitHub {
    owner = "tinfoilsh";
    repo = "tinfoil-proxy";
    inherit (pinned) rev hash;
  };

  # The proxy here serves programs, never a browser, and a browser on the
  # same machine reaches its port. So it refuses any request with `Origin`
  # or `Sec-Fetch-Site`, one of which a current browser adds to every
  # request a page makes to a loopback address, with the 403 it now gives a
  # Host other than its port on loopback. Its tests, changed to hold this,
  # run in the build.
  patches = [ patch ];

  # The menu-bar app under app/ is Electron and not part of the Go build.
  subPackages = [ "." ];

  env.CGO_ENABLED = 0;
  ldflags = [
    "-s"
    "-w"
    # The version it reports, as 0.2's verification document and 0.3's
    # `--version` do; unset, "devel".
    "-X main.buildVersion=v${pinned.version}"
  ];

  meta = {
    description = "Verified local proxy to Tinfoil secure enclaves";
    homepage = "https://github.com/tinfoilsh/tinfoil-proxy";
    license = [
      lib.licenses.asl20
      # github.com/tinfoilsh/tinfoil-go/verifier (0.2.3) or /verify (0.3.0),
      # the enclave verifier it builds in. Its other Go modules are MIT, BSD,
      # ISC or Apache-2.0.
      lib.licenses.agpl3Plus
    ];
    mainProgram = "tinfoil-proxy";
  };
}
