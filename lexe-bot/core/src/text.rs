//! Labels, such as a chat's title, a routine's name or a tool call's
//! detail, and the characters that can make one read as other than it is.

/// `text` as a label of at most `max` characters: on one line, each run of
/// white space one space, without control characters or those that
/// [`misleads`], and with no space at either end. `None` if nothing is
/// left.
pub fn label(text: &str, max: usize) -> Option<String> {
    let dropped = |c: char| c.is_control() && !c.is_whitespace() || misleads(c);
    let kept = text.replace(dropped, "");
    let line = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = match line.char_indices().nth(max) {
        Some((end, _)) => line[..end].trim_end().to_owned(),
        None => line,
    };
    (!line.is_empty()).then_some(line)
}

/// Whether `c` can make a label read as other than it is: a bidirectional
/// embedding, override or isolate, as [`reorders`] says; a direction mark,
/// which can move the punctuation and spaces beside it; or a zero-width
/// space, word joiner or byte order mark, which hides in a word. The
/// joiners (U+200C, U+200D) can't, and scripts and emoji need them.
pub fn misleads(c: char) -> bool {
    let unseen = [
        '\u{061C}', '\u{200B}', '\u{200E}', '\u{200F}', '\u{2060}', '\u{FEFF}',
    ];
    reorders(c) || unseen.contains(&c)
}

/// Whether `c` is a bidirectional embedding, override or isolate, which
/// can make the text after it read backwards.
pub fn reorders(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn labels() {
        let label = |text: &str| label(text, 10);
        assert_eq!(label("Water them").as_deref(), Some("Water them"));
        assert_eq!(
            label(" Wa\u{7}ter\n\tthem ").as_deref(),
            Some("Water them")
        );
        assert_eq!(label("\u{202E}Water\u{200F}").as_deref(), Some("Water"));
        assert_eq!(label("Water the plants").as_deref(), Some("Water the"));
        assert_eq!(label("語".repeat(12).as_str()), Some("語".repeat(10)));
        assert_eq!(label("👩\u{200D}🌾").as_deref(), Some("👩\u{200D}🌾"));
        assert_eq!(label(" \n\u{200B} "), None);
    }

    #[test]
    fn what_misleads() {
        let reordering =
            ('\u{202A}'..='\u{202E}').chain('\u{2066}'..='\u{2069}');
        for c in reordering {
            assert!(reorders(c) && misleads(c), "{c:?}");
        }
        for c in [
            '\u{061C}', '\u{200B}', '\u{200E}', '\u{200F}', '\u{2060}',
            '\u{FEFF}',
        ] {
            assert!(misleads(c) && !reorders(c), "{c:?}");
        }
        for c in [
            'a', ' ', '語', '\u{200C}', '\u{200D}', '\u{202F}', '\u{206A}',
        ] {
            assert!(!misleads(c), "{c:?}");
        }
    }
}
