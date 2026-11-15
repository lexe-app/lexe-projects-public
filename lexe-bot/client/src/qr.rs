//! QR codes, which a UI draws for another device to scan, such as a
//! LexeConnect link or an invoice: the modules, which the UI paints.

use fast_qr::{ECL, Mode, QRBuilder, Version};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// A QR code's modules, without the quiet zone: the UI leaves a margin of 4
/// modules or more around them.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct QrCode {
    /// Modules a side.
    pub size: u32,
    /// Each module, row by row from the top left: whether it is dark.
    pub dark: Vec<bool>,
}

/// The least version, 77 modules a side, so that short data draws at the
/// scale of longer data, as in the Lexe wallet (`lexe-qr`).
const MIN_VERSION: Version = Version::V15;

/// `data` as a QR code, by the Lexe wallet's rule: byte mode, which every
/// wallet reads, at the least version with the most error correction that
/// holds it, or else a larger one. None past 2,953 bytes, which no QR code
/// holds.
#[cfg_attr(feature = "uniffi", uniffi::export(name = "qr_code"))]
pub fn encode(data: &str) -> Option<QrCode> {
    // What each level holds in bytes, at the least version, then at most.
    let (ecl, version) = match data.len() {
        0..=220 => (ECL::H, Some(MIN_VERSION)),
        221..=292 => (ECL::Q, Some(MIN_VERSION)),
        293..=412 => (ECL::M, Some(MIN_VERSION)),
        413..=2_331 => (ECL::M, None),
        _ => (ECL::L, None),
    };
    let mut builder = QRBuilder::new(data);
    builder.mode(Mode::Byte).ecl(ecl);
    if let Some(version) = version {
        builder.version(version);
    }
    let qr = builder.build().ok()?;
    let dark = qr.data[..qr.size * qr.size]
        .iter()
        .map(|module| module.value())
        .collect();
    let size = u32::try_from(qr.size).expect("At most 177");
    Some(QrCode { size, dark })
}

#[cfg(test)]
mod test {
    use super::*;

    /// `data` as fast_qr makes it at `ecl` and `version`.
    fn made(data: &str, ecl: ECL, version: Option<Version>) -> Vec<bool> {
        let mut builder = QRBuilder::new(data);
        builder.mode(Mode::Byte).ecl(ecl);
        if let Some(version) = version {
            builder.version(version);
        }
        let qr = builder.build().unwrap();
        let modules = qr.data[..qr.size * qr.size].iter();
        modules.map(|module| module.value()).collect()
    }

    /// Short data draws at the least version with the most error correction
    /// that holds it; longer data at the least version that holds it, with
    /// less.
    #[test]
    fn encodes_by_the_lexe_wallets_rule() {
        let cases = [
            (1, ECL::H, Some(MIN_VERSION), 77),
            (220, ECL::H, Some(MIN_VERSION), 77),
            (221, ECL::Q, Some(MIN_VERSION), 77),
            (292, ECL::Q, Some(MIN_VERSION), 77),
            (293, ECL::M, Some(MIN_VERSION), 77),
            (412, ECL::M, Some(MIN_VERSION), 77),
            (413, ECL::M, None, 81),
            (2_331, ECL::M, None, 177),
            (2_332, ECL::L, None, 161),
            (2_953, ECL::L, None, 177),
        ];
        for (len, ecl, version, size) in cases {
            let data = "x".repeat(len);
            let qr = encode(&data).unwrap();
            assert_eq!(qr.size, size, "{len}");
            assert_eq!(qr.dark, made(&data, ecl, version), "{len}");
        }
        assert_eq!(encode(&"x".repeat(2_954)), None);
    }

    /// The modules go row by row: the finder pattern's ring and core are
    /// dark in the top left, and the timing pattern alternates along row 6.
    #[test]
    fn lays_out_rows_from_the_top_left() {
        let qr = encode("lexe.bot").unwrap();
        let size = qr.size as usize;
        let dark = |row: usize, column: usize| qr.dark[row * size + column];
        assert!((0..7).all(|i| dark(0, i) && dark(6, i) && dark(i, 0)));
        assert!(!dark(1, 1) && dark(2, 2) && dark(4, 4) && !dark(5, 5));
        assert!(!dark(7, 7));
        let timing = (8..size - 8).map(|column| dark(6, column));
        assert!(timing.enumerate().all(|(i, dark)| dark == (i % 2 == 0)));
        assert!(dark(0, size - 1) && dark(size - 1, 0));
    }
}
