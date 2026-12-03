//! The characters that can make a label, such as a chat's title or a tool
//! call's detail, read as other than it is.

/// Whether `c` can make a label read as other than it is: a bidirectional
/// embedding, override or isolate, as [`reorders`] says; a direction mark,
/// which can move the punctuation and spaces beside it; or a zero-width
/// space, word joiner or byte order mark, which hides in a word. The
/// joiners (U+200C, U+200D) can't, and scripts and emoji need them.
pub fn misleads(c: char) -> bool {
    let unseen = ['\u{061C}', '\u{200B}', '\u{200E}', '\u{200F}', '\u{2060}', '\u{FEFF}'];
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
    fn what_misleads() {
        let reordering = ('\u{202A}'..='\u{202E}').chain('\u{2066}'..='\u{2069}');
        for c in reordering {
            assert!(reorders(c) && misleads(c), "{c:?}");
        }
        for c in ['\u{061C}', '\u{200B}', '\u{200E}', '\u{200F}', '\u{2060}', '\u{FEFF}'] {
            assert!(misleads(c) && !reorders(c), "{c:?}");
        }
        for c in ['a', ' ', '語', '\u{200C}', '\u{200D}', '\u{202F}', '\u{206A}'] {
            assert!(!misleads(c), "{c:?}");
        }
    }
}
