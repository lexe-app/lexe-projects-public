//! Credit and money in words: the one place the clients turn an amount into
//! text, which the UIs call through their bindings.

use lexe_bot_core::api::ModelPrice;

/// One credit, in USD micro-dollars: a tenth of a cent.
pub(crate) const CREDIT_MICRO: i64 = 1_000;
/// One cent, in USD micro-dollars.
pub(crate) const CENT_MICRO: i64 = 10_000;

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

/// How far below zero a balance of `micro` USD micro-dollars is, as
/// [`words`] reads it without the sign: `15,000 credits` for −15,000.
pub(crate) fn below_zero_words(micro: i64) -> String {
    helpers::signed("", micro.div_euclid(CREDIT_MICRO))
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

/// `micro` USD micro-dollars charged, as a price: whole credits, rounded
/// up, so that a price never reads lower than it is: `75 credits`.
pub(crate) fn price_words(micro: u64) -> String {
    helpers::counted(helpers::credits_up(micro))
}

/// A model's `price` per million tokens, as a picker shows it: whole
/// credits, rounded up as [`price_words`], for input, cached input where it
/// is priced apart, and output: `900 in · 15 cached · 2,175 out`.
pub(crate) fn model_price_words(price: &ModelPrice) -> String {
    let credits = |micro| helpers::grouped(helpers::credits_up(micro));
    let (input, output) =
        (credits(price.input_micro), credits(price.output_micro));
    match price.cached_input_micro {
        Some(cached) => {
            let cached = credits(cached);
            format!("{input} in · {cached} cached · {output} out")
        }
        None => format!("{input} in · {output} out"),
    }
}

/// `cents` USD cents, as a price: whole dollars grouped by thousands, and
/// cents only where there are some: `$25`, `$12.50`, `$1,000`.
#[cfg_attr(feature = "uniffi", uniffi::export(name = "dollar_words"))]
pub fn dollars(cents: i64) -> String {
    let sign = if cents < 0 { "−" } else { "" };
    let cents = cents.unsigned_abs();
    let dollars = helpers::grouped(cents / 100);
    match cents % 100 {
        0 => format!("{sign}${dollars}"),
        rest => format!("{sign}${dollars}.{rest:02}"),
    }
}

/// The credit a top-up of `cents` USD cents buys, in words: `25,000 credits`
/// for $25.
#[cfg_attr(feature = "uniffi", uniffi::export(name = "top_up_credit_words"))]
pub fn top_up_words(cents: i64) -> String {
    words(cents.saturating_mul(CENT_MICRO))
}

pub(crate) mod helpers {
    /// `credits`, with `sign` in front of their count: `−1 credit`.
    pub(super) fn signed(sign: &str, credits: i64) -> String {
        let counted = counted(credits.unsigned_abs());
        format!("{sign}{counted}")
    }

    /// `micro` USD micro-dollars in whole credits, rounded up.
    pub(super) fn credits_up(micro: u64) -> u64 {
        micro.div_ceil(super::CREDIT_MICRO.unsigned_abs())
    }

    /// `credits` with their unit: `1 credit`, `2,175 credits`.
    pub(super) fn counted(credits: u64) -> String {
        let unit = if credits == 1 { "credit" } else { "credits" };
        let credits = grouped(credits);
        format!("{credits} {unit}")
    }

    /// `n`, its digits grouped by thousands: `1,234,567`.
    pub(crate) fn grouped(n: u64) -> String {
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
    fn says_below_zero_as_the_balance_reads() {
        for micro in [-1, -1_000, -1_001, -15_000_000, i64::MIN] {
            let below = below_zero_words(micro);
            assert_eq!(format!("−{below}"), words(micro), "{micro}");
        }
        assert_eq!(below_zero_words(-15_000_000), "15,000 credits");
    }

    #[test]
    fn says_dollars() {
        let cases = [
            (0, "$0"),
            (5, "$0.05"),
            (1_000, "$10"),
            (1_250, "$12.50"),
            (2_500, "$25"),
            (100_000, "$1,000"),
            (123_456_789, "$1,234,567.89"),
            (-1_250, "−$12.50"),
        ];
        for (cents, expected) in cases {
            assert_eq!(dollars(cents), expected, "{cents}");
        }
    }

    #[test]
    fn says_what_a_top_up_buys() {
        let cases = [
            (1_000, "10,000 credits"),
            (1_250, "12,500 credits"),
            (2_500, "25,000 credits"),
            (100_000, "1,000,000 credits"),
        ];
        for (cents, expected) in cases {
            assert_eq!(top_up_words(cents), expected, "{cents}");
        }
    }

    #[test]
    fn says_prices_toward_more_credit() {
        let cases = [
            (0, "0 credits"),
            (1, "1 credit"),
            (1_000, "1 credit"),
            (1_001, "2 credits"),
            (75_000, "75 credits"),
            (2_175_000, "2,175 credits"),
        ];
        for (micro, expected) in cases {
            assert_eq!(price_words(micro), expected, "{micro}");
        }

        let mut price = ModelPrice {
            input_micro: 900_000,
            output_micro: 2_174_001,
            cached_input_micro: Some(15_000),
        };
        let words = model_price_words(&price);
        assert_eq!(words, "900 in · 15 cached · 2,175 out");
        price.cached_input_micro = None;
        assert_eq!(model_price_words(&price), "900 in · 2,175 out");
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
