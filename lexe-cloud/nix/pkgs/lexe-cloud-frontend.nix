# The website (`../../frontend`), built with the browser's verifier and the
# landing page prerendered, as `just frontend-build` builds it to its out/.
# The control plane serves these files as they are.
{
  buildNpmPackage,
  lexe-cloud-wasm,
  lib,
  # The environment's release log policy, which the site trusts hosts by.
  logPolicy,
  # Where the source is published, which `/transparency` links, or null.
  sourceUrl,
}:
let
  frontend = ../../frontend;
in
buildNpmPackage {
  pname = "lexe-cloud-frontend";
  version = "0.0.0";

  src = lib.fileset.toSource {
    root = frontend;
    fileset = lib.fileset.difference frontend (
      lib.fileset.unions (
        map (dir: lib.fileset.maybeMissing (frontend + "/${dir}")) [
          "dist-ssr"
          "node_modules"
          "out"
          "wasm"
        ]
      )
    );
  };
  npmDepsHash = "sha256-W1rrutsuXuZ/n8qUHIsksbBlxH3/KTMj2RlW2F+gWbU=";
  env = {
    LEXE_CLOUD_LOG_POLICY = "${logPolicy}";
  }
  // lib.optionalAttrs (sourceUrl != null) { LEXE_CLOUD_SOURCE_URL = sourceUrl; };

  preBuild = ''
    cp -r ${lexe-cloud-wasm} wasm
    chmod -R u+w wasm
  '';
  installPhase = ''
    runHook preInstall
    cp -r out $out
    runHook postInstall
  '';
}
