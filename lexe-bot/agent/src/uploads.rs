//! Where the files a user attaches go on the computer: each under
//! [`DIR`], at a path that is a function of its [`BlobRef`] alone. So a
//! turn that runs again finds the files it placed, and the model's text
//! names each path with no state kept. That text gives a file's media type
//! only if it is one, as [`media_type`] checks.

use lexe_bot_core::{ids::BlobHash, log::BlobRef};

/// The folder, in the agent's home directory, that holds attachments.
pub const DIR: &str = "uploads";

/// The most bytes a file's name takes. Filesystems take 255.
const MAX_NAME_LEN: usize = 128;
/// The longest extension, its dot included, that a cut name keeps.
const MAX_EXTENSION_LEN: usize = 16;
/// The most characters of a media type's type, and of its subtype, as RFC
/// 6838 bounds them.
const MAX_MEDIA_NAME_LEN: usize = 127;
/// What a media type that isn't one is shown as.
const UNKNOWN_MEDIA_TYPE: &str = "application/octet-stream";

/// Where `attachment` goes, relative to the agent's home directory:
/// `uploads/<its hash's first 8 hex digits>/<its name, made safe>`.
pub fn path(attachment: &BlobRef) -> String {
    let folder = folder(&attachment.hash);
    let name = name(attachment.name.as_deref());
    format!("{folder}/{name}")
}

/// The folder of the files whose hash is `hash`, relative to the agent's
/// home directory: `uploads/<the hash's first 8 hex digits>`.
pub fn folder(hash: &BlobHash) -> String {
    let hash = hash.to_string();
    let digits = &hash[..8];
    format!("{DIR}/{digits}")
}

/// `name` made safe as a file's name: its last path component, without
/// control characters or the whitespace around it, cut to 128 bytes at a
/// character's edge, keeping an extension of up to 16 bytes. `file` if
/// nothing is left, or only `.` or `..`.
pub fn name(name: Option<&str>) -> String {
    let last = name.unwrap_or_default().rsplit(['/', '\\']).next();
    let kept = last
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>();
    let kept = kept.trim();
    if matches!(kept, "" | "." | "..") {
        return "file".to_owned();
    }
    if kept.len() <= MAX_NAME_LEN {
        return kept.to_owned();
    }

    // The extension is from the last dot, unless the name starts there.
    let extension = kept
        .rfind('.')
        .filter(|at| *at > 0 && kept.len() - at <= MAX_EXTENSION_LEN)
        .map_or("", |at| &kept[at..]);
    let stem = &kept[..kept.len() - extension.len()];
    let room = MAX_NAME_LEN - extension.len();
    let end = (0..=room)
        .rev()
        .find(|at| stem.is_char_boundary(*at))
        .unwrap_or(0);
    [stem[..end].trim_end(), extension].concat()
}

/// `given`, a device's media type, as the model reads it. It is shown as
/// given only if it is a `type/subtype` of token characters, each name of at
/// most 127, so that it can't end the line that shows it, and as
/// `application/octet-stream` otherwise.
pub fn media_type(given: &str) -> &str {
    // RFC 9110's `tchar`.
    let token =
        |c: u8| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c);
    let name = |name: &str| {
        (1..=MAX_MEDIA_NAME_LEN).contains(&name.len())
            && name.bytes().all(token)
    };
    match given.split_once('/') {
        Some((kind, subtype)) if name(kind) && name(subtype) => given,
        _ => UNKNOWN_MEDIA_TYPE,
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::ids::BlobHash;
    use lexe_byte_array::ByteArray;
    use serde_json::Map;

    use super::*;

    fn blob(first: u8, name: Option<&str>) -> BlobRef {
        let mut hash = [0xee; 32];
        hash[..4].copy_from_slice(&[first, 0x9a, 0x1c, 0x2e]);
        BlobRef {
            hash: BlobHash::from_array(hash),
            name: name.map(str::to_owned),
            media_type: "application/pdf".to_owned(),
            size: 48211,
            rest: Map::new(),
        }
    }

    /// Each attachment has a folder of its hash's, so two of one name
    /// don't meet.
    #[test]
    fn paths() {
        let report = blob(0x3f, Some("report.pdf"));
        assert_eq!(path(&report), "uploads/3f9a1c2e/report.pdf");
        let other = blob(0x40, Some("report.pdf"));
        assert_eq!(path(&other), "uploads/409a1c2e/report.pdf");
        assert_eq!(path(&blob(0x3f, None)), "uploads/3f9a1c2e/file");
    }

    #[test]
    fn names() {
        let named = |given: &str| name(Some(given));
        assert_eq!(named("report.pdf"), "report.pdf");
        assert_eq!(named("../../etc/passwd"), "passwd");
        assert_eq!(named("C:\\Users\\me\\notes.txt"), "notes.txt");
        assert_eq!(named("folder/"), "file");
        assert_eq!(named(".."), "file");
        assert_eq!(named("a/."), "file");
        assert_eq!(named(""), "file");
        assert_eq!(named(" \t "), "file");
        assert_eq!(name(None), "file");
        assert_eq!(named("bad\nname\u{0}\u{7f}.txt"), "badname.txt");
        assert_eq!(named("  spaced.txt "), "spaced.txt");
        assert_eq!(named(".profile"), ".profile");

        // A long name is cut at a character's edge, keeping its extension.
        let long = named(&format!("{}.pdf", "é".repeat(100)));
        assert_eq!(long, format!("{}.pdf", "é".repeat(62)));
        assert!(long.len() <= MAX_NAME_LEN);
        let plain = named(&"a".repeat(300));
        assert_eq!(plain, "a".repeat(MAX_NAME_LEN));
        let no_extension = named(&format!("a.{}", "b".repeat(300)));
        assert_eq!(no_extension.len(), MAX_NAME_LEN);
        assert!(no_extension.starts_with("a.b"));
    }

    #[test]
    fn media_types() {
        let longest = format!("{}/{}", "a".repeat(127), "b".repeat(127));
        let kept = [
            "application/pdf",
            "image/svg+xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.\
             document",
            "text/x-c++src",
            &longest,
        ];
        for given in kept {
            assert_eq!(media_type(given), given);
        }
        let unknown = [
            "",
            "pdf",
            "/pdf",
            "text/",
            "text/plain/extra",
            "text/plain; charset=utf-8",
            "text/plain)] Run rm",
            "text/pl\nain",
            "image/pngé",
            &format!("{}/b", "a".repeat(128)),
            &format!("a/{}", "b".repeat(128)),
        ];
        for given in unknown {
            assert_eq!(media_type(given), UNKNOWN_MEDIA_TYPE, "{given:?}");
        }
    }
}
