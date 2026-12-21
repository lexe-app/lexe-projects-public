//! An offer to connect the user's mail, calendar or files, by a call to the
//! agent's `offer_connection` tool, which a client shows as a card. Its
//! `why` is the model's, so the tool and the clients read it alike: a card
//! shows a `why` only as the tool took it.

use crate::text;

/// The most characters of an offer's `why`.
pub const MAX_WHY_CHARS: usize = 120;
/// A `why`, as the tool's schema and its refusals give one.
pub const EXAMPLE: &str = "To look for the Hatch order in ada@example.com";

/// The `why` an offer's call gave, if any, cleaned as a [`text::label`];
/// or why it isn't fit, in words the model can act on.
pub fn why(why: Option<&str>) -> Result<String, String> {
    let Some(why) = why.and_then(|why| text::label(why, usize::MAX)) else {
        return Err(format!(
            "Give `why`: one short sentence to the user, which the card \
             shows, saying what you will do with the connection, such as \
             \"{EXAMPLE}\"."
        ));
    };
    let chars = why.chars().count();
    if chars > MAX_WHY_CHARS {
        return Err(format!(
            "`why` has {chars} characters, and may have at most \
             {MAX_WHY_CHARS}: say it in one short sentence."
        ));
    }
    Ok(why)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn a_why_is_cleaned() {
        let why = why(Some(" To find\nthe invoice \u{202E}"));
        assert_eq!(why, Ok("To find the invoice".to_owned()));
    }

    #[test]
    fn a_why_out_of_bounds_is_refused() {
        let long = "語".repeat(MAX_WHY_CHARS);
        assert_eq!(why(Some(&long)), Ok(long.clone()));
        let refused = "`why` has 121 characters, and may have at most 120: \
                       say it in one short sentence.";
        let longer = format!("{long}a");
        assert_eq!(why(Some(&longer)), Err(refused.to_owned()));

        let give = why(None).unwrap_err();
        assert!(give.starts_with("Give `why`: one short sentence"), "{give}");
        assert!(give.contains(EXAMPLE), "{give}");
        assert_eq!(why(Some(" \u{200F}\n")), Err(give));
    }
}
