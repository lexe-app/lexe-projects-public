//! Money in words: the one place the clients turn an amount into text, which
//! the UIs call through their bindings.

/// `micro` USD micro-dollars as a person reads them: dollars and cents, the
/// dollars grouped by thousands, and a minus sign below zero. Whole cents
/// are rounded toward less credit, so a balance never reads higher than it
/// is, nor a charge lower. An amount under a cent, but not zero, reads
/// "under $0.01", with its sign.
pub fn words(micro: i64) -> String {
    let sign = if micro < 0 { "−" } else { "" };
    if micro != 0 && micro.unsigned_abs() < 10_000 {
        return format!("{sign}under $0.01");
    }
    let cents = micro.div_euclid(10_000).unsigned_abs();
    let dollars = helpers::grouped(cents / 100);
    let cents = cents % 100;
    format!("{sign}${dollars}.{cents:02}")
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
            (0, "$0.00"),
            (1, "under $0.01"),
            (9_999, "under $0.01"),
            (10_000, "$0.01"),
            (-1, "−under $0.01"),
            (-10_000, "−$0.01"),
            (-10_001, "−$0.02"),
            (19_999, "$0.01"),
            (12_345_678_901, "$12,345.67"),
            (-1_000_000_000_000, "−$1,000,000.00"),
            (i64::MIN, "−$9,223,372,036,854.78"),
        ];
        for (micro, expected) in cases {
            assert_eq!(words(micro), expected, "{micro}");
        }
    }
}
