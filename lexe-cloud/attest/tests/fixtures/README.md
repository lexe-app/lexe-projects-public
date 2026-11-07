# Test fixtures

Evidence from `agentvm-tdx-test` (Standard_DC4es_v6, westus), first gathered
for the proof-of-cloud prototype (`lexe-cloud/proto/proof-of-cloud`, which
describes how).
None of it is secret.

- `azure-1-quote.bin`: TD quote taken 2026-11-06 05:40 UTC (first boot).
- `azure-2-quote.bin`: TD quote taken 07:06 UTC (after a reboot).
- `azure-2-hcl-report.bin`: vTPM NV `0x01400001`.
- `azure-2-ak-cert.der`: vTPM NV `0x01C101D0`, NV padding trimmed.
- `azure-vtpm-intermediates.pem`: the CAs between that certificate and
  Microsoft's root, leaf side first ("Azure Cloud Virtual TPM CA - 25", then
  "Azure Cloud Virtual TPM CA 2025"), fetched via the AIA URLs.
- `tee-fail-quote.bin`: a quote forged with TEE.fail's extracted PCK.
  Taken from the Proof of Cloud alliance's test fixture
  (`proofofcloud/verifiers` `tests/quote-no-poc.bin`, Apache-2.0).
  Intel has since revoked its PCK.

Made for these tests:

- `azure-3-doc.json`: a complete attestation document for release 0.1.0,
  assembled by hand on the same VM on 2026-11-07 05:08 UTC, a boot on
  another host (PPID `3057…`).
  It answers nonce `537b9566…` with TLS certificate hash `750b4f33…`, which
  is SHA-256 of the string `lexe-cloud-attest test tls cert` (see
  `src/test_utils.rs`):
  - TPM quote: `tpm2_quote -c 0x81000003 -l sha256:4,9,11 -g sha256 -q
    <qualifying data>`, with `-m` as `attest` and `-s` as `signature`, and
    the PCR values from `tpm2_pcrread`;
  - HCL report: NV `0x01400001` as read, with its zero padding;
  - TD quote: IMDS `POST /acc/tdquote` with the HCL report's 1024-byte TD
    report, base64url (the whole HCL report exceeds IMDS's 2048-byte limit);
  - AK chain: NV `0x01C101D0` trimmed to its DER length, then the two
    intermediates.

  Azure reissued the AK certificate for this boot (new subject and serial,
  valid from 2026-11-07, same key).
  The runtime claims, and so REPORT_DATA, are the same as boot 2's.

- `azure-collateral.json`, `tee-fail-collateral.json`: Intel PCS collateral
  for those quotes (FMSPC `90c06f000000` and `c0806f000000`), fetched
  2026-11-07 04:56 UTC with
  `lexe-cloud-attest fetch-collateral --quote <quote> -o <file>`.
  It expires 2026-12-07; the tests pin their clock to just after the fetch.
- `test-ak-key.pem`: an RSA-2048 key that stands in for a vTPM AK, to sign
  synthetic TPM quotes.
- `azure-3-manifest.json`: the flake's `manifest` output for a release 0.1.0
  that predicts `azure-3-doc.json`'s PCRs, which the release log tests publish.
  That VM ran Ubuntu, so the image ID stands in: the SHA-256 of
  `lexe-cloud-attest test image`.

`../real_doc.rs` verifies any other document, such as one hostd serves.
