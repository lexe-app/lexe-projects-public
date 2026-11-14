//! Credit in words: the one place the clients turn an amount into text, which
//! the UIs call through their bindings.

/// One credit, in USD micro-dollars: a tenth of a cent.
const CREDIT_MICRO: i64 = 1_000;

/// `micro` USD micro-dollars held, as a balance, as a person reads them:
/// whole credits, grouped by thousands, with a minus sign below zero. They
/// are rounded toward less credit, so a balance never reads higher than it
/// is. A balance under a credit, but above zero, reads "under 1 credit".
#[cfg_attr(feature = "uniffi", uniffi::export(name = "credit_words"))]
pub fn words(micro: i64) -> String {
    if 0 < micro && micro < CREDIT_MICRO {
        return "under 1 credit".to_owned();
    }
    let sign = if micro < 0 { "−" } else { "" };
    helpers::signed(sign, micro.div_euclid(CREDIT_MICRO))
}

/// `micro` USD micro-dollars gained or spent, as a row of the credit
/// history, as a person reads them: whole credits with their sign, `+` or
/// `−`, so that a credit and a debit read apart without colour. They are
/// rounded toward less credit, so a charge never reads lower than it is;
/// and an amount under a credit, but not zero, reads as 1 credit.
pub fn signed_words(micro: i64) -> String {
    let sign = match micro.signum() {
        1 => "+",
        -1 => "−",
        _ => "",
    };
    let credits = match micro.unsigned_abs() < CREDIT_MICRO.unsigned_abs() {
        true => micro.signum(),
        false => micro.div_euclid(CREDIT_MICRO),
    };
    helpers::signed(sign, credits)
}

mod helpers {
    /// `credits`, with `sign` in front of their count: `−1 credit`.
    pub(super) fn signed(sign: &str, credits: i64) -> String {
        let credits = credits.unsigned_abs();
        let unit = if credits == 1 { "credit" } else { "credits" };
        let credits = grouped(credits);
        format!("{sign}{credits} {unit}")
    }

    /// `n`, its digits grouped by thousands: `1,234,567`.
    pub(super) fn grouped(n: u64) -> String {
        let digits = n.to_string();
        let mut grouped = String::with_capacity(digits.len() * 4 / 3);
        for (i, digit) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                grouped.push(',');
            }
            grouped.push(digit);
        }
        grouped
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn says_balances_toward_less_credit() {
        let cases = [
            (0, "0 credits"),
            (1, "under 1 credit"),
            (999, "under 1 credit"),
            (1_000, "1 credit"),
            (1_999, "1 credit"),
            (-1, "−1 credit"),
            (-999, "−1 credit"),
            (-1_000, "−1 credit"),
            (-1_001, "−2 credits"),
            (12_340_000, "12,340 credits"),
            (i64::MIN, "−9,223,372,036,854,776 credits"),
        ];
        for (micro, expected) in cases {
            assert_eq!(words(micro), expected, "{micro}");
        }
    }

    #[test]
    fn says_signed_amounts_toward_less_credit() {
        let cases = [
            (0, "0 credits"),
            (1, "+1 credit"),
            (999, "+1 credit"),
            (1_000, "+1 credit"),
            (1_999, "+1 credit"),
            (5_000_000, "+5,000 credits"),
            (-1, "−1 credit"),
            (-999, "−1 credit"),
            (-1_000, "−1 credit"),
            (-1_001, "−2 credits"),
            (i64::MIN, "−9,223,372,036,854,776 credits"),
        ];
        for (micro, expected) in cases {
            assert_eq!(signed_words(micro), expected, "{micro}");
        }
    }
}
