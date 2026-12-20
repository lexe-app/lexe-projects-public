# tinfoil-proxy 0.2.3, kept for lexebot's document reader and version check.
import ./package.nix {
  source = ./source.json;
  patch = ./refuse-web-pages.patch;
}
