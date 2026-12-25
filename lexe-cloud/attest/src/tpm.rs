//! The vTPM quote: a `TPMS_ATTEST` from `TPM2_Quote` and its
//! `TPMT_SIGNATURE`, as marshalled by the TPM (TPM 2.0 Library Part 2,
//! big-endian). Only RSA signatures over SHA-256 are accepted, which is
//! what an Azure vTPM's RSA-2048 AK produces.

use std::collections::BTreeMap;

use lexe_cloud_core::{
    attest::TpmQuote,
    measure::{AzureCvmMeasurements, Sha256Digest},
    role::{ROLE_PCR, RecordedRole},
};
use rsa::{Pkcs1v15Sign, Pss, RsaPublicKey, traits::PublicKeyParts};
use sha2::{Digest, Sha256};

use crate::VerifyError;

const TPM_GENERATED_VALUE: u32 = 0xff54_4347;
const TPM_ST_ATTEST_QUOTE: u16 = 0x8018;
const TPM_ALG_SHA256: u16 = 0x000b;
const TPM_ALG_RSASSA: u16 = 0x0014;
const TPM_ALG_RSAPSS: u16 = 0x0016;

/// A `TPMS_ATTEST` of type `TPM_ST_ATTEST_QUOTE`.
#[derive(Debug)]
pub struct QuoteAttest<'a> {
    /// The signing key's TPM name.
    pub qualified_signer: &'a [u8],
    /// The caller's qualifying data.
    pub extra_data: &'a [u8],
    pub clock: u64,
    pub reset_count: u32,
    pub restart_count: u32,
    /// Whether the clock has never gone backwards.
    pub safe: bool,
    pub firmware_version: u64,
    pub pcr_selections: Vec<PcrSelection>,
    /// Hash of the selected PCR values, in selection order.
    pub pcr_digest: &'a [u8],
}

/// One bank's selected PCRs, ascending.
#[derive(Debug, Eq, PartialEq)]
pub struct PcrSelection {
    pub hash_alg: u16,
    pub pcrs: Vec<u8>,
}

/// A `TPMT_SIGNATURE` with an RSA scheme over SHA-256.
#[derive(Debug)]
pub struct QuoteSignature<'a> {
    pub scheme: RsaScheme,
    pub signature: &'a [u8],
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RsaScheme {
    Pkcs1v15,
    Pss,
}

/// Checks that `quote` is a TPM quote by `ak` over `qualifying_data` and
/// the OS PCRs, and returns them, with what the role register records if the
/// quote covers it.
pub fn verify_quote(
    quote: &TpmQuote,
    ak: &RsaPublicKey,
    qualifying_data: &[u8; 32],
) -> Result<(AzureCvmMeasurements, Option<RecordedRole>), VerifyError> {
    let attest = QuoteAttest::parse(&quote.attest)?;
    let signature = QuoteSignature::parse(&quote.signature)?;
    if !signature.verify(ak, &quote.attest) {
        return Err(VerifyError::TpmSignatureInvalid);
    }
    if attest.extra_data != qualifying_data {
        return Err(VerifyError::TpmExtraDataMismatch);
    }

    // One selection: the SHA-256 bank, including the OS PCRs.
    let [selection] = attest.pcr_selections.as_slice() else {
        return Err(VerifyError::PcrSelectionInvalid);
    };
    let has_os_pcrs = AzureCvmMeasurements::PCRS
        .iter()
        .all(|pcr| selection.pcrs.contains(pcr));
    if selection.hash_alg != TPM_ALG_SHA256 || !has_os_pcrs {
        return Err(VerifyError::PcrSelectionInvalid);
    }

    // The document's values are exactly the selected PCRs, and hash to the
    // attested digest in index order.
    if !quote.pcrs.keys().eq(&selection.pcrs) {
        return Err(VerifyError::PcrSetMismatch);
    }
    if pcr_digest(&quote.pcrs) != attest.pcr_digest {
        return Err(VerifyError::PcrDigestMismatch);
    }

    let measurements = quote
        .azure_cvm_measurements()
        .expect("the selection includes the OS PCRs");
    let role = quote.pcrs.get(&ROLE_PCR).map(RecordedRole::read);
    Ok((measurements, role))
}

/// SHA-256 over the PCR values in index order: the PCR digest a quote over
/// exactly these PCRs carries.
pub fn pcr_digest(pcrs: &BTreeMap<u8, Sha256Digest>) -> [u8; 32] {
    pcrs.values()
        .fold(Sha256::new(), |hasher, value| hasher.chain_update(value))
        .finalize()
        .into()
}

impl<'a> QuoteAttest<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, VerifyError> {
        let mut r = Reader(bytes);
        if r.u32()? != TPM_GENERATED_VALUE {
            return Err(VerifyError::TpmQuoteMalformed("not TPM-generated"));
        }
        if r.u16()? != TPM_ST_ATTEST_QUOTE {
            return Err(VerifyError::TpmQuoteMalformed("not a quote"));
        }
        let qualified_signer = r.tpm2b()?;
        let extra_data = r.tpm2b()?;
        let clock = r.u64()?;
        let reset_count = r.u32()?;
        let restart_count = r.u32()?;
        let safe = r.u8()? != 0;
        let firmware_version = r.u64()?;

        // TPML_PCR_SELECTION: a count, then TPMS_PCR_SELECTION bitmaps
        // where bit `j` of byte `i` selects PCR `8 * i + j`.
        let count = r.u32()?;
        if count > 16 {
            return Err(VerifyError::TpmQuoteMalformed("too many PCR banks"));
        }
        let mut pcr_selections = Vec::new();
        for _ in 0..count {
            let hash_alg = r.u16()?;
            let size = usize::from(r.u8()?);
            if size > 32 {
                return Err(VerifyError::TpmQuoteMalformed(
                    "PCR bitmap too big",
                ));
            }
            let bitmap = r.take(size)?;
            let pcrs = (0..size * 8)
                .filter(|i| bitmap[i / 8] & (1 << (i % 8)) != 0)
                .map(|i| u8::try_from(i).unwrap())
                .collect();
            pcr_selections.push(PcrSelection { hash_alg, pcrs });
        }
        let pcr_digest = r.tpm2b()?;
        r.finish()?;

        Ok(Self {
            qualified_signer,
            extra_data,
            clock,
            reset_count,
            restart_count,
            safe,
            firmware_version,
            pcr_selections,
            pcr_digest,
        })
    }
}

impl<'a> QuoteSignature<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, VerifyError> {
        let mut r = Reader(bytes);
        let scheme = match r.u16()? {
            TPM_ALG_RSASSA => RsaScheme::Pkcs1v15,
            TPM_ALG_RSAPSS => RsaScheme::Pss,
            _ =>
                return Err(VerifyError::TpmQuoteMalformed(
                    "not an RSA signature",
                )),
        };
        if r.u16()? != TPM_ALG_SHA256 {
            return Err(VerifyError::TpmQuoteMalformed(
                "signature hash is not SHA-256",
            ));
        }
        let signature = r.tpm2b()?;
        r.finish()?;
        Ok(Self { scheme, signature })
    }

    /// Whether this signs `attest` with `key`.
    pub fn verify(&self, key: &RsaPublicKey, attest: &[u8]) -> bool {
        let digest = Sha256::digest(attest);
        match self.scheme {
            RsaScheme::Pkcs1v15 => key
                .verify(Pkcs1v15Sign::new::<Sha256>(), &digest, self.signature)
                .is_ok(),
            // TPMs salt with the digest length or with the most the key
            // allows, depending on their version and FIPS mode.
            RsaScheme::Pss => {
                let max_salt = key.size().saturating_sub(digest.len() + 2);
                [digest.len(), max_salt].into_iter().any(|salt| {
                    let pss = Pss::new_with_salt::<Sha256>(salt);
                    key.verify(pss, &digest, self.signature).is_ok()
                })
            }
        }
    }
}

/// A big-endian reader that fails on truncation.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    const TRUNCATED: VerifyError = VerifyError::TpmQuoteMalformed("truncated");

    fn take(&mut self, n: usize) -> Result<&'a [u8], VerifyError> {
        let (head, tail) = self.0.split_at_checked(n).ok_or(Self::TRUNCATED)?;
        self.0 = tail;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], VerifyError> {
        let (head, tail) = self.0.split_first_chunk().ok_or(Self::TRUNCATED)?;
        self.0 = tail;
        Ok(*head)
    }

    fn u8(&mut self) -> Result<u8, VerifyError> {
        Ok(u8::from_be_bytes(self.array()?))
    }

    fn u16(&mut self) -> Result<u16, VerifyError> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32, VerifyError> {
        Ok(u32::from_be_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64, VerifyError> {
        Ok(u64::from_be_bytes(self.array()?))
    }

    /// A `TPM2B_*`: a `u16` size, then that many bytes.
    fn tpm2b(&mut self) -> Result<&'a [u8], VerifyError> {
        let size = self.u16()?;
        self.take(usize::from(size))
    }

    fn finish(self) -> Result<(), VerifyError> {
        if !self.0.is_empty() {
            return Err(VerifyError::TpmQuoteMalformed("trailing bytes"));
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod test {
    use lexe_cloud_core::{
        admission::{MODE_PCR, WAKE_PCR},
        attest::{Evidence, qualifying_data},
        role::Role,
    };
    use rand::{SeedableRng, rngs::StdRng};
    use rsa::RsaPrivateKey;

    use super::*;
    use crate::test_utils::*;

    /// Marshals a quote's `TPMS_ATTEST` over `pcrs` in the SHA-256 bank.
    fn attest_bytes(
        extra_data: &[u8],
        pcrs: &BTreeMap<u8, Sha256Digest>,
    ) -> Vec<u8> {
        let mut bitmap = [0u8; 3];
        for pcr in pcrs.keys() {
            bitmap[usize::from(pcr / 8)] |= 1 << (pcr % 8);
        }
        attest_with(extra_data, &[(TPM_ALG_SHA256, &bitmap)], &pcr_digest(pcrs))
    }

    fn attest_with(
        extra_data: &[u8],
        selections: &[(u16, &[u8])],
        pcr_digest: &[u8],
    ) -> Vec<u8> {
        let tpm2b = |out: &mut Vec<u8>, data: &[u8]| {
            out.extend(u16::try_from(data.len()).unwrap().to_be_bytes());
            out.extend(data);
        };
        let mut out = Vec::new();
        out.extend(TPM_GENERATED_VALUE.to_be_bytes());
        out.extend(TPM_ST_ATTEST_QUOTE.to_be_bytes());
        // A SHA-256 TPM name: alg id and digest.
        tpm2b(&mut out, &[[0x00, 0x0b].as_slice(), &[0xaa; 32]].concat());
        tpm2b(&mut out, extra_data);
        out.extend(1234u64.to_be_bytes()); // clock
        out.extend(5u32.to_be_bytes()); // reset count
        out.extend(0u32.to_be_bytes()); // restart count
        out.push(1); // safe
        out.extend(0x2023_0001u64.to_be_bytes()); // firmware version
        out.extend(u32::try_from(selections.len()).unwrap().to_be_bytes());
        for (hash_alg, bitmap) in selections {
            out.extend(hash_alg.to_be_bytes());
            out.push(u8::try_from(bitmap.len()).unwrap());
            out.extend(*bitmap);
        }
        tpm2b(&mut out, pcr_digest);
        out
    }

    fn signature_bytes(alg: u16, hash_alg: u16, signature: &[u8]) -> Vec<u8> {
        let size = u16::try_from(signature.len()).unwrap();
        [
            &alg.to_be_bytes()[..],
            &hash_alg.to_be_bytes(),
            &size.to_be_bytes(),
            signature,
        ]
        .concat()
    }

    fn sign_rsassa(key: &RsaPrivateKey, attest: &[u8]) -> Vec<u8> {
        let digest = Sha256::digest(attest);
        let signature =
            key.sign(Pkcs1v15Sign::new::<Sha256>(), &digest).unwrap();
        signature_bytes(TPM_ALG_RSASSA, TPM_ALG_SHA256, &signature)
    }

    fn sign_pss(key: &RsaPrivateKey, attest: &[u8], salt: usize) -> Vec<u8> {
        let mut rng = StdRng::seed_from_u64(0);
        let digest = Sha256::digest(attest);
        let pss = Pss::new_with_salt::<Sha256>(salt);
        let signature = key.sign_with_rng(&mut rng, pss, &digest).unwrap();
        signature_bytes(TPM_ALG_RSAPSS, TPM_ALG_SHA256, &signature)
    }

    fn os_pcrs() -> BTreeMap<u8, Sha256Digest> {
        let pcrs = AzureCvmMeasurements::PCRS
            .map(|index| (index, Sha256Digest::new([index; 32])));
        BTreeMap::from(pcrs)
    }

    fn quote(attest: Vec<u8>, pcrs: BTreeMap<u8, Sha256Digest>) -> TpmQuote {
        let signature = sign_rsassa(&test_key(), &attest);
        TpmQuote {
            attest,
            signature,
            pcrs,
        }
    }

    pub(crate) fn signed_quote(
        binding: &[u8; 32],
        pcrs: BTreeMap<u8, Sha256Digest>,
    ) -> TpmQuote {
        quote(attest_bytes(binding, &pcrs), pcrs)
    }

    fn verify(
        quote: &TpmQuote,
    ) -> Result<(AzureCvmMeasurements, Option<RecordedRole>), VerifyError> {
        verify_quote(quote, &test_key().to_public_key(), &QD)
    }

    const QD: [u8; 32] = [7; 32];

    #[test]
    fn valid_quotes_verify() {
        let key = test_key();
        let attest = attest_bytes(&QD, &os_pcrs());
        let expected = AzureCvmMeasurements {
            pcr4: Sha256Digest::new([4; 32]),
            pcr9: Sha256Digest::new([9; 32]),
            pcr11: Sha256Digest::new([11; 32]),
        };
        let max_salt = 256 - 32 - 2;
        for signature in [
            sign_rsassa(&key, &attest),
            sign_pss(&key, &attest, 32),
            sign_pss(&key, &attest, max_salt),
        ] {
            let quote = TpmQuote {
                attest: attest.clone(),
                signature,
                pcrs: os_pcrs(),
            };
            assert_eq!(verify(&quote).unwrap(), (expected, None));
        }

        // More PCRs than the OS ones are fine, if all are given.
        let mut pcrs = os_pcrs();
        pcrs.insert(7, Sha256Digest::new([7; 32]));
        let quote = quote(attest_bytes(&QD, &pcrs), pcrs);
        assert_eq!(verify(&quote).unwrap(), (expected, None));
    }

    /// A quote that covers the role register says what it records.
    #[test]
    fn quotes_read_the_role_register() {
        let kms = Role::KmsHost.register_value();
        let container = Role::ContainerHost.register_value();
        for (value, recorded) in [
            (Sha256Digest::new([0; 32]), RecordedRole::Unset),
            (kms, RecordedRole::Role(Role::KmsHost)),
            (container, RecordedRole::Role(Role::ContainerHost)),
            (Role::KmsHost.digest(), RecordedRole::Other),
        ] {
            let mut pcrs = os_pcrs();
            pcrs.insert(ROLE_PCR, value);
            // Both the old selection and the extended v1 selection
            // yield the same role, including to a KMS verifier.
            for admission in [false, true] {
                if admission {
                    pcrs.insert(MODE_PCR, Sha256Digest::new([0; 32]));
                    pcrs.insert(WAKE_PCR, Sha256Digest::new([0; 32]));
                }
                let mut quote = quote(attest_bytes(&QD, &pcrs), pcrs.clone());
                let (_, role) = verify(&quote).unwrap();
                assert_eq!(role, Some(recorded));
                quote.pcrs.insert(MODE_PCR, Sha256Digest::new([1; 32]));
                assert!(verify(&quote).is_err());
            }
        }
    }

    #[test]
    fn real_quote_verifies() {
        let doc = azure_3_doc();
        let Evidence::AzureCvm(evidence) = &doc.evidence else {
            unreachable!()
        };
        let (nonce, tls_cert) = azure_3_challenge();
        let qd = qualifying_data(&nonce, &tls_cert);
        let quote = &evidence.tpm_quote;
        verify_quote(quote, &azure_ak_pub(), &qd).unwrap();

        let attest = QuoteAttest::parse(&quote.attest).unwrap();
        assert_eq!(
            attest.pcr_selections,
            [PcrSelection {
                hash_alg: TPM_ALG_SHA256,
                pcrs: vec![4, 9, 11]
            }]
        );
        let signature = QuoteSignature::parse(&quote.signature).unwrap();
        assert_eq!(signature.scheme, RsaScheme::Pkcs1v15);
    }

    #[test]
    fn parses_fields() {
        let attest = attest_bytes(&QD, &os_pcrs());
        let parsed = QuoteAttest::parse(&attest).unwrap();
        assert_eq!(parsed.extra_data, QD);
        assert_eq!(parsed.clock, 1234);
        assert_eq!(parsed.reset_count, 5);
        assert!(parsed.safe);
        assert_eq!(
            parsed.pcr_selections,
            [PcrSelection {
                hash_alg: TPM_ALG_SHA256,
                pcrs: vec![4, 9, 11]
            }]
        );
    }

    #[test]
    fn signature_must_be_the_aks() {
        let mut quote = quote(attest_bytes(&QD, &os_pcrs()), os_pcrs());
        assert_eq!(
            verify_quote(&quote, &azure_ak_pub(), &QD),
            Err(VerifyError::TpmSignatureInvalid)
        );
        // Extra data changed after signing.
        let offset = 4 + 2 + 2 + 34 + 2;
        quote.attest[offset] ^= 1;
        assert_eq!(verify(&quote), Err(VerifyError::TpmSignatureInvalid));
    }

    #[test]
    fn extra_data_must_bind_the_session() {
        let quote = quote(attest_bytes(&[8; 32], &os_pcrs()), os_pcrs());
        assert_eq!(verify(&quote), Err(VerifyError::TpmExtraDataMismatch));
    }

    #[test]
    fn selection_must_be_sha256_os_pcrs() {
        let digest = pcr_digest(&os_pcrs());
        let os_bitmap = [0x10, 0x0a, 0x00];
        for selections in [
            // PCR 11 missing.
            vec![(TPM_ALG_SHA256, [0x10, 0x02, 0x00].as_slice())],
            // The SHA-1 bank.
            vec![(0x0004, os_bitmap.as_slice())],
            // Two banks.
            vec![(TPM_ALG_SHA256, os_bitmap.as_slice()), (0x0004, &os_bitmap)],
            vec![],
        ] {
            let quote =
                quote(attest_with(&QD, &selections, &digest), os_pcrs());
            assert_eq!(verify(&quote), Err(VerifyError::PcrSelectionInvalid));
        }
    }

    #[test]
    fn pcr_values_must_match_the_digest() {
        let attest = attest_bytes(&QD, &os_pcrs());

        let mut pcrs = os_pcrs();
        pcrs.insert(9, Sha256Digest::new([0; 32]));
        assert_eq!(
            verify(&quote(attest.clone(), pcrs)),
            Err(VerifyError::PcrDigestMismatch)
        );

        let mut missing = os_pcrs();
        missing.remove(&9);
        let mut extra = os_pcrs();
        extra.insert(0, Sha256Digest::new([0; 32]));
        for pcrs in [missing, extra] {
            assert_eq!(
                verify(&quote(attest.clone(), pcrs)),
                Err(VerifyError::PcrSetMismatch)
            );
        }
    }

    #[test]
    fn malformed_quotes_fail() {
        let attest = attest_bytes(&QD, &os_pcrs());
        let mut not_generated = attest.clone();
        not_generated[0] = 0;
        let mut not_quote = attest.clone();
        not_quote[5] = 0x17; // TPM_ST_ATTEST_CERTIFY
        let mut trailing = attest.clone();
        trailing.push(0);
        let truncated = attest[..attest.len() - 1].to_vec();
        for attest in
            [not_generated, not_quote, trailing, truncated, Vec::new()]
        {
            assert!(matches!(
                verify(&quote(attest, os_pcrs())),
                Err(VerifyError::TpmQuoteMalformed(_))
            ));
        }

        let valid = quote(attest.clone(), os_pcrs());
        let ecdsa =
            [&0x0018u16.to_be_bytes()[..], &valid.signature[2..]].concat();
        let sha1 =
            signature_bytes(TPM_ALG_RSASSA, 0x0004, &valid.signature[6..]);
        for signature in [ecdsa, sha1, valid.signature[..10].to_vec()] {
            let quote = TpmQuote {
                signature,
                ..valid.clone()
            };
            assert!(matches!(
                verify(&quote),
                Err(VerifyError::TpmQuoteMalformed(_))
            ));
        }
    }
}
