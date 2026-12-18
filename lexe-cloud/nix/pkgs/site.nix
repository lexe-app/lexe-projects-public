# The site and the verifier it runs, from `pkgs`, as the control plane
# serves them. The site trusts staging's release log;
# `lexe-cloud-frontend.override { logPolicy = ...; }` trusts another's.
{ pkgs }:
rec {
  lexe-cloud-frontend = pkgs.callPackage ./lexe-cloud-frontend.nix {
    inherit lexe-cloud-wasm;
    logPolicy = ../hosts/staging-log-policy.json;
    # This repository, whose commits releases name.
    sourceUrl = "https://github.com/lexe-app/lexe-projects-public";
  };
  lexe-cloud-wasm = pkgs.callPackage ./lexe-cloud-wasm.nix { };
}
