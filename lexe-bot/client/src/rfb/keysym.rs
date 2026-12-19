//! The X keysyms of what a person types: the keys a `KeyboardEvent` names
//! and the characters of text. Written from X11's keysymdef.h.

/// The keysym of the key that a `KeyboardEvent` names `key`, at `code`, or
/// `None` for a key with none here.
pub(crate) fn of_key(key: &str, code: &str) -> Option<u32> {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return of_char(c);
    }

    let right = code.ends_with("Right");
    let keysym = match key {
        "Backspace" => 0xff08,
        "Tab" => 0xff09,
        "Clear" => 0xff0b,
        "Enter" => 0xff0d,
        "Pause" => 0xff13,
        "ScrollLock" => 0xff14,
        "Escape" => 0xff1b,
        "Home" => 0xff50,
        "ArrowLeft" => 0xff51,
        "ArrowUp" => 0xff52,
        "ArrowRight" => 0xff53,
        "ArrowDown" => 0xff54,
        "PageUp" => 0xff55,
        "PageDown" => 0xff56,
        "End" => 0xff57,
        "Select" => 0xff60,
        "PrintScreen" => 0xff61,
        "Execute" => 0xff62,
        "Insert" => 0xff63,
        "Undo" => 0xff65,
        "Redo" => 0xff66,
        "ContextMenu" => 0xff67,
        "Find" => 0xff68,
        "Cancel" => 0xff69,
        "Help" => 0xff6a,
        "ModeChange" => 0xff7e,
        "NumLock" => 0xff7f,
        "CapsLock" => 0xffe5,
        "AltGraph" => 0xfe03,
        "Delete" => 0xffff,
        "Shift" if right => 0xffe2,
        "Shift" => 0xffe1,
        "Control" if right => 0xffe4,
        "Control" => 0xffe3,
        "Alt" if right => 0xffea,
        "Alt" => 0xffe9,
        // A Mac's Command goes as Super, as noVNC sends it.
        "Meta" | "OS" | "Super" if right => 0xffec,
        "Meta" | "OS" | "Super" => 0xffeb,
        "Hyper" if right => 0xffee,
        "Hyper" => 0xffed,
        // F1 to F24 follow one another from F1's 0xffbe.
        _ => {
            let n = key.strip_prefix('F')?.parse::<u32>().ok()?;
            return (1..=24).contains(&n).then(|| 0xffbd_u32.checked_add(n))?;
        }
    };
    Some(keysym)
}

/// The keysym that types `c`, or `None` for a control character with no
/// key. A Latin-1 character's is its code point, and any other's is its
/// code point plus 0x01000000.
pub(crate) fn of_char(c: char) -> Option<u32> {
    let keysym = match c {
        '\t' => 0xff09,
        '\n' | '\r' => 0xff0d,
        c if c.is_control() => return None,
        c if c <= '\u{ff}' => u32::from(c),
        c => 0x0100_0000 | u32::from(c),
    };
    Some(keysym)
}
