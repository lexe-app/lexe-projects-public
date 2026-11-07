//! Just enough DER to trim an NV index's padding off a certificate and to
//! chain certificates by name. Nothing here checks a signature.

const SEQUENCE: u8 = 0x30;
/// `[0]`, which tags a certificate's optional version.
const CONTEXT_0: u8 = 0xa0;

/// The DER element at the start of `bytes`, without whatever follows it.
pub fn first_element(bytes: &[u8]) -> Option<&[u8]> {
    let (_, _, rest) = split_tlv(bytes)?;
    Some(&bytes[..bytes.len() - rest.len()])
}

/// A certificate's issuer and subject as raw DER `Name`s, which chain
/// building compares byte for byte.
pub fn issuer_and_subject(cert: &[u8]) -> Option<(&[u8], &[u8])> {
    let (SEQUENCE, cert, _) = split_tlv(cert)? else {
        return None;
    };
    let (SEQUENCE, tbs, _) = split_tlv(cert)? else {
        return None;
    };
    // TBSCertificate: [0] version (optional), serialNumber, signature,
    // issuer, validity, subject, ...
    let mut fields = elements(tbs).peekable();
    fields.next_if(|(tag, _)| *tag == CONTEXT_0);
    let mut fields = fields.map(|(_, element)| element);
    let issuer = fields.nth(2)?;
    let subject = fields.nth(1)?;
    Some((issuer, subject))
}

/// The tag and whole encoding of each element in `bytes`, until the first
/// malformed one.
fn elements(mut bytes: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    std::iter::from_fn(move || {
        let (tag, _, rest) = split_tlv(bytes)?;
        let element = &bytes[..bytes.len() - rest.len()];
        bytes = rest;
        Some((tag, element))
    })
}

/// Splits the element at the start of `bytes` into its tag, its value and
/// the bytes after it. Definite lengths of up to 4 bytes only.
fn split_tlv(bytes: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = bytes.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (len, rest) = if first < 0x80 {
        (usize::from(first), rest)
    } else {
        let (len_bytes, rest) =
            rest.split_at_checked(usize::from(first & 0x7f))?;
        if len_bytes.is_empty() || len_bytes.len() > 4 {
            return None;
        }
        let len = len_bytes
            .iter()
            .fold(0usize, |len, &b| (len << 8) | usize::from(b));
        (len, rest)
    };
    let (value, rest) = rest.split_at_checked(len)?;
    Some((tag, value, rest))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn split_tlv_lengths() {
        assert_eq!(
            split_tlv(&[0x04, 0x02, 1, 2, 3]),
            Some((0x04, [1, 2].as_slice(), [3].as_slice()))
        );
        let long = [&[0x04, 0x81, 0x80][..], &[9; 0x80]].concat();
        assert_eq!(split_tlv(&long).unwrap().1.len(), 0x80);
        // Truncated value, indefinite length, truncated length.
        assert_eq!(split_tlv(&[0x04, 0x03, 1, 2]), None);
        assert_eq!(split_tlv(&[0x30, 0x80, 0, 0]), None);
        assert_eq!(split_tlv(&[0x04, 0x82, 1]), None);
    }
}
