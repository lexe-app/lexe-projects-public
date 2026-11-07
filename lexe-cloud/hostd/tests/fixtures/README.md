# Fixtures

Public evidence from Azure TDX CVMs (westus); none of it is secret.

- `azure-hcl-report.bin`, `azure-ak-cert.der`: `agentvm-tdx-test`, copies
  of the proof-of-cloud samples `azure-2-hcl-report.bin` (the NV index dump
  of `0x01400001`, padding included) and `azure-2-ak-cert.der` (the AK
  certificate from `0x01C101D0`, padding trimmed), which also serve as the
  verifier's fixtures in `attest/tests/fixtures/`.
- `azure-quote-attest.bin`, `azure-quote-pcrs.bin`: `agentvm-nixos-cvm`,
  2026-11-07: `tpm2_quote -c 0x81000003 -l sha256:4,9,11 -q 07..07 -m
  attest.bin -o pcrs.bin -F values` (32 bytes of `0x07` as extra data).
