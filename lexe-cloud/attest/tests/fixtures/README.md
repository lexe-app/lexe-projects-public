# Test fixtures

Evidence from `agentvm-tdx-test` (Standard_DC4es_v6, westus), first gathered
for the proof-of-cloud prototype (`lexe-cloud/proto/proof-of-cloud`, which
describes how). None of it is secret.

- `azure-1-quote.bin`: TD quote taken 2026-11-06 05:40 UTC (first boot).
- `azure-2-quote.bin`: TD quote taken 07:06 UTC (after a reboot).
- `azure-2-hcl-report.bin`: vTPM NV `0x01400001`.
- `azure-2-ak-cert.der`: vTPM NV `0x01C101D0`, NV padding trimmed.
- `tee-fail-quote.bin`: a quote forged with TEE.fail's extracted PCK. Taken
  from the Proof of Cloud alliance's test fixture (`proofofcloud/verifiers`
  `tests/quote-no-poc.bin`, Apache-2.0). Intel has since revoked its PCK.
