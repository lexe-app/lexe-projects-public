# tinfoil-proxy 0.3.0, for the host's search proxy alone: 0.2.3 no longer
# verifies Tinfoil's search enclave, and 0.3.0's verification document is
# one lexebot doesn't read yet. Update with `./update.sh`.
{
  buildGo127Module,
  callPackage,
  fetchurl,
  go_1_27,
}:
let
  # tinfoil-go 0.17.0, which it builds in, needs Go 1.27.4 or later, and
  # this nixpkgs has 1.27.3: so nixos-26.05's own expression, at the point
  # release that branch has since moved to.
  go = go_1_27.overrideAttrs {
    version = "1.27.5";
    src = fetchurl {
      url = "https://go.dev/dl/go1.27.5.src.tar.gz";
      hash = "sha256-cri6xmlmaxpycG8HA7q/iTbzFhg6/UzcR5rbKlmzR3k=";
    };
  };
in
callPackage
  (import ./package.nix {
    source = ./search.json;
    patch = ./search.patch;
    passthru.updateScript = ./update.sh;
  })
  {
    buildGoModule = buildGo127Module.override { inherit go; };
  }
