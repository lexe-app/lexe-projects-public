/**
 * The lines to run on a computer for `origin`'s deployment: its installer,
 * then the login. The login names the backend, as lexebot may have been
 * installed from another deployment.
 */
export function computerCommands(origin: string) {
  return {
    install: `curl -fsSL ${origin}/releases/install.sh | sh`,
    login: `lexebot login --backend ${origin}`,
  };
}
