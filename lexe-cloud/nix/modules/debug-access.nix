# Debug-only operator access: sshd on 22022 and a `deploy` user with
# password-less sudo, keyed to Max's and Philip's hardware keys (from the
# Lexe monorepo's nix/identities.nix), teammates' GitHub keys and the
# lexe-agent key. Production hosts must not import this: an image with a
# login has a different measurement and should never be released a container
# key.
{
  # sshd as in Lexe's common.nix: a non-standard port, keys only.
  services.openssh = {
    enable = true;
    ports = [ 22022 ];
    openFirewall = true;
    hostKeys = [
      {
        type = "ed25519";
        path = "/etc/ssh/ssh_host_ed25519_key";
      }
    ];
    settings = {
      PasswordAuthentication = false;
      KbdInteractiveAuthentication = false;
      PermitRootLogin = "no";
      X11Forwarding = false;
    };
  };

  users.mutableUsers = false;
  users.users.deploy = {
    isNormalUser = true;
    extraGroups = [ "wheel" ];
    openssh.authorizedKeys.keys = [
      # maxfangx: YubiKey 5C (keychain), 5Ci (Foster City)
      "sk-ssh-ed25519@openssh.com AAAAGnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29tAAAAIL/Smc1+9QKgnrbTu2aD4dJ6oJHvqknfPQ+cnHhMAnnRAAAABHNzaDo= maxfangx-lexe-yubikey-5c"
      "sk-ssh-ed25519@openssh.com AAAAGnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29tAAAAIIKPySsm4csE2kBtfD3rnkRv59Sj9Okety7ZPjke0YiHAAAABHNzaDo= maxfangx-lexe-yubikey-5ci"
      # phlip9: desktop and laptop YubiKeys
      "sk-ssh-ed25519@openssh.com AAAAGnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29tAAAAIJYwYvspWuW6qWDDJAu46K55j/PKx3VfFaWI0lV3obUqAAAABHNzaDo= phlip9@phlipdesk"
      "sk-ssh-ed25519@openssh.com AAAAGnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29tAAAAIP/8j7BMuNsn+aXTjm3LP8mDR8q/GylbrkGVBn1PBrwhAAAABHNzaDo= phlip9-5ci-fips"
      # phlip9 and nicolft: GitHub keys (github.com/<user>.keys)
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJVAYmRoPORn07Camt2dinqL+WjmgGvdeROx+LJRtz1r phlip9-github-1"
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB8fM2oK1Em18xUEDjPcE91zaMdURU9eGIdi/Qt+Blz7 phlip9-github-2"
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIEnaavzLzk/SdwxNdHZ1pYSRXhTD1hY5nVOi9HLGEBrL nicolft-github"
      # Lexe's AI agents
      "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFalb6e9NTMXCdAXoU9gHNQqw1AdaBGjzFyc8XVWly/p lexe-agent-ed25519-2026_03_16"
    ];
  };
  security.sudo.wheelNeedsPassword = false;

  # `deploy` pushes unsigned closures with `nix copy` / `nixos-rebuild`.
  nix.settings.trusted-users = [ "@wheel" ];

  lexe-cloud.release.debug = true;
}
