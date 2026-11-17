# lexe-projects-public

Attestable artifacts used by various Lexe projects: the code a machine
proves it is running, and the code that checks the proof. It is public so
that anyone can read it, rebuild it, and verify a machine against it.

- `lexe-bot/`: [lexe.bot](https://lexe.bot), an AI agent with its own
  computer. Its daemon's shared types: key derivation, the sealed chat log
  and its model, the API and the end-to-end encrypted agent session.
- `lexe-cloud/`: [lexe.cloud](https://lexe.cloud), a confidential desktop
  on Intel TDX. The measured host image, the daemon inside it, the
  attestation verifier, the release log's tools, and a client CLI.

This repo is a read-only mirror of the `public/` folder of Lexe's private
projects repo, where Lexe's newer products start out. Much of what is here
will move to [`lexe-app/lexe-public`](https://github.com/lexe-app/lexe-public),
the public part of the Lexe monorepo, as each product matures.

## License

All files in this repository are licensed under the [PolyForm Noncommercial
License 1.0.0](https://polyformproject.org/licenses/noncommercial/1.0.0/),
unless otherwise indicated.

Lexe recognizes the value of open-source. To give back to the open-source
community, Lexe commits to switching to the MIT license or other permissive
open-source license once Lexe is in a financially stable position.

© 2026 Lexe Corporation
