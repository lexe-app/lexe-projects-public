//! A mail's HTML as text, for a mail without a text part. A small pass of
//! its own rather than a parser, which a mail's HTML needs no more of: a
//! block's tags and `<br>` end lines, a link keeps its target after its
//! text, entities are decoded, and what a reader doesn't see (`script`,
//! `style`, `title`, comments) is dropped.

/// `html`, as text.
pub fn text(html: &str) -> String {
    let mut out = String::new();
    // The targets of the links open, innermost last.
    let mut links = Vec::<Option<String>>::new();
    // The element whose content is dropped, until it closes.
    let mut hidden = None::<String>;
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        if hidden.is_none() {
            helpers::push_text(&mut out, &rest[..lt]);
        }
        let tag_start = &rest[lt..];
        if let Some(comment) = tag_start.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        // A `<` that starts no tag is text.
        let starts_tag = tag_start[1..].starts_with(|c: char| {
            c.is_ascii_alphabetic() || c == '/' || c == '!'
        });
        if !starts_tag {
            if hidden.is_none() {
                out.push('<');
            }
            rest = &tag_start[1..];
            continue;
        }
        let Some(gt) = tag_start.find('>') else {
            rest = tag_start;
            break;
        };
        let tag = &tag_start[1..gt];
        rest = &tag_start[gt + 1..];

        let closing = tag.starts_with('/');
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if let Some(hidden_name) = &hidden {
            if closing && name == *hidden_name {
                hidden = None;
            }
            continue;
        }
        match name.as_str() {
            "script" | "style" | "title" if !closing => hidden = Some(name),
            "br" => out.push('\n'),
            "li" if !closing => {
                helpers::end_line(&mut out);
                out.push_str("- ");
            }
            "td" | "th" if !closing => out.push(' '),
            "a" if !closing => links.push(helpers::attribute(tag, "href")),
            "a" =>
                if let Some(Some(href)) = links.pop()
                    && (href.starts_with("http") || href.starts_with("mailto:"))
                {
                    out.push_str(&format!(" ({href})"));
                },
            "p" | "div" | "tr" | "table" | "ul" | "ol" | "blockquote"
            | "pre" | "hr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
            | "section" | "article" | "header" | "footer" =>
                helpers::end_line(&mut out),
            _ => (),
        }
    }
    if hidden.is_none() {
        helpers::push_text(&mut out, rest);
    }
    helpers::tidy(&out)
}

mod helpers {
    /// Appends `text`, decoded, with each run of whitespace one space, as a
    /// browser shows it.
    pub(super) fn push_text(out: &mut String, text: &str) {
        for c in decode(text).chars() {
            match c.is_whitespace() {
                true =>
                    if !out.is_empty() && !out.ends_with([' ', '\n']) {
                        out.push(' ');
                    },
                false => out.push(c),
            }
        }
    }

    /// Ends the line, unless it is empty.
    pub(super) fn end_line(out: &mut String) {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
    }

    /// `tag`'s attribute `name`, decoded, if it has one.
    pub(super) fn attribute(tag: &str, name: &str) -> Option<String> {
        let lower = tag.to_ascii_lowercase();
        let at = lower.find(&format!("{name}="))? + name.len() + 1;
        let value = &tag[at..];
        let value = match value.chars().next()? {
            quote @ ('"' | '\'') => value[1..].split(quote).next()?,
            _ => value.split(|c: char| c.is_whitespace()).next()?,
        };
        Some(decode(value))
    }

    /// `text` with its character references decoded: the numeric ones, and the
    /// named ones mail uses most.
    fn decode(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(amp) = rest.find('&') {
            out.push_str(&rest[..amp]);
            rest = &rest[amp..];
            let reference = rest[1..]
                .find(';')
                .filter(|end| *end <= 10)
                .and_then(|end| Some((reference(&rest[1..=end])?, end)));
            match reference {
                Some((c, end)) => {
                    out.push(c);
                    rest = &rest[end + 2..];
                }
                None => {
                    out.push('&');
                    rest = &rest[1..];
                }
            }
        }
        out.push_str(rest);
        out
    }

    /// The character `name`, a reference's name, stands for.
    fn reference(name: &str) -> Option<char> {
        if let Some(number) = name.strip_prefix('#') {
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            return char::from_u32(code);
        }
        Some(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => ' ',
            "ndash" => '–',
            "mdash" => '—',
            "hellip" => '…',
            "lsquo" => '‘',
            "rsquo" => '’',
            "ldquo" => '“',
            "rdquo" => '”',
            "copy" => '©',
            "reg" => '®',
            "euro" => '€',
            _ => return None,
        })
    }

    /// `text` with each line trimmed, and at most one blank line in a row.
    pub(super) fn tidy(text: &str) -> String {
        let mut out = Vec::<&str>::new();
        for line in text.lines().map(str::trim) {
            if line.is_empty() && out.last().is_none_or(|last| last.is_empty())
            {
                continue;
            }
            out.push(line);
        }
        while out.last().is_some_and(|last| last.is_empty()) {
            out.pop();
        }
        out.join("\n")
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn html_reads_as_text() {
        let html = "<!DOCTYPE html><html><head><title>Hi</title>\
            <style>p { color: red }</style></head>\
            <body><!-- a comment --><p>Dear&nbsp;Ada,</p>\
            <p>The   meeting\n  moved to <b>Friday</b>.<br>See \
            <a href=\"https://example.com/a?b=1&amp;c=2\">the plan</a>.</p>\
            <ul><li>One</li><li>Two &amp; three</li></ul>\
            <script>alert(1)</script><p>&#8220;Bye&#x201D; &bogus; 1 < 2</p>\
            </body></html>";
        let expected = "Dear Ada,\n\
            The meeting moved to Friday.\n\
            See the plan (https://example.com/a?b=1&c=2).\n\
            - One\n\
            - Two & three\n\
            “Bye” &bogus; 1 < 2";
        assert_eq!(text(html), expected);
    }
}
