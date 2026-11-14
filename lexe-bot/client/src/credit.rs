//! Credit in words: the one place the clients turn an amount into text, which
//! the UIs call through their bindings.

/// One credit, in USD micro-dollars: a tenth of a cent.
const CREDIT_MICRO: i64 = 1_000;

/// `micro` USD micro-dollars as a person reads them: whole credits, grouped by
/// thousands, with a minus sign below zero. They are rounded toward less
/// credit, so a balance never reads higher than it is, nor a charge lower.
/// An amount under a credit, but not zero, reads "under 1 credit", with its
/// sign.
#[cfg_attr(feature = "uniffi", uniffi::export(name = "credit_words"))]
pub fn words(micro: i64) -> String {
    let sign = if micro < 0 { "−" } else { "" };
    if micro != 0 && micro.unsigned_abs() < CREDIT_MICRO.unsigned_abs() {
        return format!("{sign}under 1 credit");
    }
    let credits = micro.div_euclid(CREDIT_MICRO).unsigned_abs();
    let unit = if credits == 1 { "credit" } else { "credits" };
    let credits = helpers::grouped(credits);
    format!("{sign}{credits} {unit}")
}

mod helpers {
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
    fn says_amounts_toward_less_credit() {
        let cases = [
            (0, "0 credits"),
            (1, "under 1 credit"),
            (999, "under 1 credit"),
            (1_000, "1 credit"),
            (1_999, "1 credit"),
            (-1, "−under 1 credit"),
            (-1_000, "−1 credit"),
            (-1_001, "−2 credits"),
            (12_340_000, "12,340 credits"),
            (i64::MIN, "−9,223,372,036,854,776 credits"),
        ];
        for (micro, expected) in cases {
            assert_eq!(words(micro), expected, "{micro}");
        }
    }
}
