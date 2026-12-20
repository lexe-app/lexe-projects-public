# lexe.cloud's own packages. The flake exposes them as `packages`, and the
# modules import this file with their own `pkgs`, so they need no overlay.
{ pkgs }:
{
  lexebot = pkgs.callPackage ./lexebot { };
  claude-code = pkgs.callPackage ./claude-code { };
  lexe-cloud-client = pkgs.callPackage ./lexe-cloud-client { };
  lexe-cloud-hostd = pkgs.callPackage ./lexe-cloud-hostd { };
  lexe-cloud-measure = pkgs.callPackage ./lexe-cloud-measure { };
  lexe-cloud-tenant = pkgs.callPackage ./lexe-cloud-tenant { };
  maple-proxy = pkgs.callPackage ./maple-proxy { };
  tinfoil-proxy = pkgs.callPackage ./tinfoil-proxy { };
  tinfoil-proxy-search = pkgs.callPackage ./tinfoil-proxy/search.nix { };
}
