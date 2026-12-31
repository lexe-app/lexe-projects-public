//! Credit and money in words: the one place the clients turn an amount into
//! text, which the UIs call through their bindings.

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

/// `micro` USD micro-dollars of the free tier's credits, at or above zero,
/// counted in whole credits rounded up, so that only none left reads 0,
/// without their unit, for a sentence that puts other words after the
/// count: `100` in `100 more arrive`.
pub(crate) fn count(micro: i64) -> String {
    helpers::grouped(helpers::free_credits(micro))
}

/// `micro` USD micro-dollars of the free tier's credits, at or above zero,
/// counted as [`count`] does: `62 free credits`, `1 free credit`.
pub(crate) fn free_words(micro: i64) -> String {
    let unit = match helpers::free_credits(micro) {
        1 => "credit",
        _ => "credits",
    };
    format!("{} free {unit}", count(micro))
}

/// What `micro` USD micro-dollars of the free tier's credits let an account
/// whose balance is `balance_micro` spend: less a balance below zero, which
/// they pay none of, but which shares their pool.
pub(crate) fn day_spendable(micro: i64, balance_micro: i64) -> i64 {
    micro.saturating_add(balance_micro.min(0)).max(0)
}

/// Whether a positive balance is in the last tenth of its allowance.
pub(crate) fn is_low(left_micro: i64, allowance_micro: i64) -> bool {
    (1..=allowance_micro / 10).contains(&left_micro)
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

/// `micro` USD micro-dollars charged, as a part of a price whose unit is
/// said once for the whole: whole credits, rounded up as [`price_words`],
/// without the unit: `375`.
pub(crate) fn part_words(micro: u64) -> String {
    helpers::grouped(helpers::credits_up(micro))
}

/// A price of `micro` USD micro-dollars per million tokens, in credits per
/// million tokens, without the unit, as [`part_words`]: `2,175`.
pub(crate) fn per_tokens(micro: u64) -> String {
    part_words(micro)
}

/// A price of `micro` USD micro-dollars per million tokens, in credits per
/// 1,000 words ([`WORD_TOKENS`]), without the unit. It is an approximation,
/// so it is rounded to the nearest: to a tenth, `3.0`, `12.1`, and under
/// 0.1 to a hundredth, `0.02`.
pub(crate) fn per_words(micro: u64) -> String {
    // The credits per 1,000 words are `scaled / per`, which `nearest` rounds
    // in `1 / parts` of a credit.
    let scaled = u128::from(micro) * WORD_TOKENS;
    let per = 1_000_000 * u128::from(CREDIT_MICRO.unsigned_abs());
    let nearest = |parts: u128| (scaled * parts + per / 2) / per;

    let hundredths = nearest(100);
    if hundredths < 10 {
        return format!("0.{hundredths:02}");
    }
    let tenths = nearest(10);
    let whole = u64::try_from(tenths / 10).unwrap_or(u64::MAX);
    let (whole, tenth) = (helpers::grouped(whole), tenths % 10);
    format!("{whole}.{tenth}")
}

/// The tokens of 1,000 words, as measured on English prose. Other languages
/// take more.
const WORD_TOKENS: u128 = 1_400;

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

/// What a credit is worth and what spends credits: the models and web
/// searches, and the cloud computer if `computer`.
pub(crate) fn worth(computer: bool) -> String {
    let (credits, dollar) = (top_up_words(100), dollars(100));
    let computer = match computer {
        true =>
            ", and for the time Cloud's computer is awake and the data that \
             it sends",
        false => "",
    };
    format!(
        "{credits} are worth {dollar}. Credits pay for your agent's models \
         and web searches{computer}."
    )
}

pub(crate) mod helpers {
    /// `credits`, with `sign` in front of their count: `−1 credit`.
    pub(super) fn signed(sign: &str, credits: i64) -> String {
        let counted = counted(credits.unsigned_abs());
        format!("{sign}{counted}")
    }

    /// `micro` USD micro-dollars in whole credits, rounded up.
    pub(crate) fn credits_up(micro: u64) -> u64 {
        micro.div_ceil(super::CREDIT_MICRO.unsigned_abs())
    }

    /// `micro` USD micro-dollars of the free tier's credits in whole
    /// credits, rounded up, none below zero.
    pub(crate) fn free_credits(micro: i64) -> u64 {
        credits_up(micro.max(0).unsigned_abs())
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

    /// The free tier's credits round up, so that 0 is said only of none.
    #[test]
    fn says_free_credits_toward_more() {
        let cases = [
            (-1, "0", "0 free credits"),
            (0, "0", "0 free credits"),
            (400, "1", "1 free credit"),
            (1_000, "1", "1 free credit"),
            (1_001, "2", "2 free credits"),
            (100_000, "100", "100 free credits"),
        ];
        for (micro, counted, words) in cases {
            assert_eq!(count(micro), counted, "{micro}");
            assert_eq!(free_words(micro), words, "{micro}");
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
            (0, "0 credits", "0"),
            (1, "1 credit", "1"),
            (1_000, "1 credit", "1"),
            (1_001, "2 credits", "2"),
            (75_000, "75 credits", "75"),
            (2_175_000, "2,175 credits", "2,175"),
        ];
        for (micro, price, part) in cases {
            assert_eq!(price_words(micro), price, "{micro}");
            assert_eq!(part_words(micro), part, "{micro}");
        }
    }

    /// A price per million tokens reads in whole credits rounded up, as
    /// [`price_words`]; per 1,000 words, an approximation, it is rounded to
    /// the nearest tenth, or the nearest hundredth under 0.1.
    #[test]
    fn says_prices_per_tokens_and_per_words() {
        // Micro-dollars per million tokens, and the credits per million
        // tokens and per 1,000 words they read as.
        let cases = [
            (0, "0", "0.00"),
            (15_000, "15", "0.02"),
            // 0.0945, and 0.0952, which takes one decimal once rounded.
            (67_500, "68", "0.09"),
            (68_000, "68", "0.1"),
            // 0.35: a half is rounded up.
            (250_000, "250", "0.4"),
            (675_000, "675", "0.9"),
            (2_174_001, "2,175", "3.0"),
            (8_625_000, "8,625", "12.1"),
            (1_000_000_000, "1,000,000", "1,400.0"),
            (u64::MAX, "18,446,744,073,709,552", "25,825,441,703,193.4"),
        ];
        for (micro, tokens, words) in cases {
            assert_eq!(per_tokens(micro), tokens, "{micro}");
            assert_eq!(per_words(micro), words, "{micro}");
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
