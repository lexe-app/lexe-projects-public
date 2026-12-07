//! HTML as text: a mail's, for a mail without a text part, and a web page's,
//! for the agent to read. A small pass of its own rather than a parser,
//! which neither needs more of: a block's tags and `<br>` end lines, a list
//! item starts with a dash, a link keeps its target after its text,
//! entities are decoded, and what a reader doesn't see (`script`, `style`,
//! `template`, `svg`, the `title`, comments) is dropped, as is a page's
//! navigation (`nav`). A page's main picture is kept by its address.

use reqwest::Url;
use serde_json::Value;

/// A web page, as text.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Page {
    /// Its `<title>`, if it has one.
    pub title: Option<String>,
    /// The address of the picture it declares its own, if it declares one
    /// that is [`MAX_PICTURE`] characters at most, `http` or `https`.
    pub picture: Option<String>,
    pub text: String,
}

/// The longest address of a page's picture kept.
pub const MAX_PICTURE: usize = 500;

/// `html`, a mail's, as text. A link keeps an `http`, `https` or `mailto`
/// target as written.
pub fn text(html: &str) -> String {
    helpers::pass(html, None).text
}

/// `html`, of the page at `base`, as text, with its title and picture. A
/// link keeps its target, resolved against `base`, if it is `http`, `https`
/// or `mailto` and not a place in the page itself. The picture is the
/// first of `og:image`, `twitter:image` and the first `image` of a JSON-LD
/// object that resolves against `base` to an address [`Page::picture`]
/// takes.
pub fn page(html: &str, base: &Url) -> Page {
    helpers::pass(html, Some(base))
}

mod helpers {
    use super::*;

    /// The pass, which keeps the title and picture, and resolves links,
    /// only with `base`.
    pub(super) fn pass(html: &str, base: Option<&Url>) -> Page {
        let mut page = Page::default();
        // The page's pictures, by how its tags declare them, best first:
        // `og:image`, `twitter:image` and JSON-LD's `image`.
        let mut pictures = [None::<String>, None, None];
        // Where the text of the JSON-LD script open starts.
        let mut json_ld = None::<usize>;
        // The targets of the links open, innermost last, each with where its
        // text starts.
        let mut links = Vec::<(Option<String>, usize)>::new();
        // The element whose content is dropped, and how many elements of its
        // name are open within it, until it closes.
        let mut hidden = None::<(String, usize)>;
        // Whether the text is the first title's.
        let mut in_title = false;
        let mut rest = html;
        while let Some(lt) = rest.find('<') {
            let text = &rest[..lt];
            match &hidden {
                None => push_text(&mut page.text, text),
                Some(_) if in_title =>
                    push_text(page.title.get_or_insert_default(), text),
                Some(_) => (),
            }
            let tag_start = &rest[lt..];
            if let Some(comment) = tag_start.strip_prefix("<!--") {
                rest =
                    comment.find("-->").map_or("", |end| &comment[end + 3..]);
                continue;
            }
            // A `<` that starts no tag is text.
            let starts_tag = tag_start[1..].starts_with(|c: char| {
                c.is_ascii_alphabetic() || c == '/' || c == '!'
            });
            if !starts_tag {
                if hidden.is_none() {
                    page.text.push('<');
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
            if let Some((hidden_name, depth)) = &mut hidden {
                match (name == *hidden_name, closing, *depth) {
                    (true, true, 0) => {
                        hidden = None;
                        in_title = false;
                        if let Some(start) = json_ld.take()
                            && pictures[2].is_none()
                        {
                            let end = html.len() - tag_start.len();
                            pictures[2] = json_ld_image(&html[start..end]);
                        }
                    }
                    (true, true, _) => *depth -= 1,
                    (true, false, _) if !tag.ends_with('/') => *depth += 1,
                    _ => (),
                }
                continue;
            }
            let out = &mut page.text;
            match name.as_str() {
                name @ ("script" | "style" | "template" | "svg" | "title"
                | "nav")
                    if !closing =>
                {
                    in_title = name == "title" && page.title.is_none();
                    let is_json_ld = || {
                        let kind = attribute(tag, "type").unwrap_or_default();
                        kind.trim().eq_ignore_ascii_case("application/ld+json")
                    };
                    if name == "script" && base.is_some() && is_json_ld() {
                        json_ld = Some(html.len() - rest.len());
                    }
                    hidden = Some((name.to_owned(), 0));
                }
                "meta" if base.is_some() => {
                    let key = attribute(tag, "property")
                        .or_else(|| attribute(tag, "name"))
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let rank = match key.trim() {
                        "og:image" => 0,
                        "twitter:image" => 1,
                        _ => continue,
                    };
                    if pictures[rank].is_none() {
                        pictures[rank] = attribute(tag, "content");
                    }
                }
                "br" => out.push('\n'),
                "li" if !closing => {
                    end_line(out);
                    out.push_str("- ");
                }
                "td" | "th" if !closing => out.push(' '),
                "a" if !closing => {
                    let href = attribute(tag, "href");
                    links.push((
                        href.and_then(|href| target(&href, base)),
                        out.len(),
                    ));
                }
                "a" =>
                    if let Some((Some(target), start)) = links.pop()
                        && out[start..].trim() != target
                    {
                        out.push_str(&format!(" ({target})"));
                    },
                "p" | "div" | "tr" | "table" | "ul" | "ol" | "dl" | "dt"
                | "dd" | "blockquote" | "pre" | "hr" | "h1" | "h2" | "h3"
                | "h4" | "h5" | "h6" | "section" | "article" | "header"
                | "footer" | "main" | "aside" | "figure" | "figcaption"
                | "form" | "details" | "summary" | "address" => end_line(out),
                _ => (),
            }
        }
        if hidden.is_none() {
            push_text(&mut page.text, rest);
        }
        page.text = tidy(&page.text);
        let title = page.title.as_deref().map(str::trim);
        page.title = title.filter(|title| !title.is_empty()).map(str::to_owned);
        page.picture = base.and_then(|base| {
            let mut pictures = pictures.into_iter().flatten();
            pictures.find_map(|picture| picture_address(&picture, base))
        });
        page
    }

    /// The address of the picture at `href`, resolved against `base`, if it
    /// is `http` or `https` and [`MAX_PICTURE`] characters at most.
    fn picture_address(href: &str, base: &Url) -> Option<String> {
        let url = base.join(href.trim()).ok()?;
        let web = matches!(url.scheme(), "http" | "https");
        (web && url.as_str().chars().count() <= MAX_PICTURE).then(|| url.into())
    }

    /// The first `image` of the JSON-LD objects in `json`, a script's text:
    /// the script's object, an object of a list it holds, or of a `@graph`.
    fn json_ld_image(json: &str) -> Option<String> {
        fn first(value: &Value) -> Option<String> {
            match value {
                Value::Array(values) => values.iter().find_map(first),
                Value::Object(object) => match object.get("image") {
                    Some(image) => address(image),
                    None => object.get("@graph").and_then(first),
                },
                _ => None,
            }
        }
        // An `image` is an address, an `ImageObject` with one, or a list
        // whose first is either.
        fn address(image: &Value) -> Option<String> {
            match image {
                Value::String(address) => Some(address.clone()),
                Value::Array(images) => images.first().and_then(address),
                Value::Object(object) => {
                    let url = object.get("url").or(object.get("contentUrl"));
                    url.and_then(Value::as_str).map(str::to_owned)
                }
                _ => None,
            }
        }
        first(&serde_json::from_str(json).ok()?)
    }

    /// The target a link to `href` shows: with `base`, resolved against it,
    /// unless a place in the page; without, as written. Either if `http`,
    /// `https` or `mailto`.
    fn target(href: &str, base: Option<&Url>) -> Option<String> {
        let Some(base) = base else {
            let kept = href.starts_with("http") || href.starts_with("mailto:");
            return kept.then(|| href.to_owned());
        };
        if href.starts_with('#') {
            return None;
        }
        let url = base.join(href.trim()).ok()?;
        matches!(url.scheme(), "http" | "https" | "mailto").then(|| url.into())
    }

    /// Appends `text`, decoded, with each run of whitespace one space, as a
    /// browser shows it.
    fn push_text(out: &mut String, text: &str) {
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
    fn end_line(out: &mut String) {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
    }

    /// `tag`'s attribute `name`, decoded, if it has one.
    fn attribute(tag: &str, name: &str) -> Option<String> {
        let lower = tag.to_ascii_lowercase();
        let key = format!("{name}=");
        // Not the end of another attribute's name, as `data-name=`.
        let (at, _) = lower
            .match_indices(&key)
            .find(|(at, _)| lower[..*at].ends_with(char::is_whitespace))?;
        let value = &tag[at + key.len()..];
        let value = match value.chars().next()? {
            quote @ ('"' | '\'') => value[1..].split(quote).next()?,
            _ => value.split(|c: char| c.is_whitespace()).next()?,
        };
        Some(decode(value))
    }

    /// `text` with its character references decoded: the numeric ones, and
    /// the named ones used most.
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
    fn tidy(text: &str) -> String {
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

    /// A page keeps its title, drops its navigation, however nested, and
    /// what isn't shown, and gives each link its target in full, once: but
    /// a place in the page, a script's, and a link whose words are its
    /// target.
    #[test]
    fn a_page_reads_as_text() {
        let base = Url::parse("https://example.com/docs/guide.html").unwrap();
        let html = "<html><head><title> The\n Guide &amp; more </title>\
            <script>if (a < b) { x = '<a href=\"/no\">'; }</script></head>\
            <body><nav><div><a href=\"/\">Home</a></div>\
            <div><a href=\"/docs/\">Docs</a></div></nav>\
            <main><h1>Guide</h1><p>Read <a href=\"intro.html\">the intro</a>, \
            <a href=\"#setup\">setup</a> and \
            <a href=\"javascript:go()\">more</a>.</p>\
            <p>Mail <a href=\"mailto:help@example.com\">us</a> or see \
            <a href=\"https://lexe.bot/\">https://lexe.bot/</a>.</p>\
            <svg><text>Logo</text></svg><template><p>Unused</p></template>\
            </main><footer>© 2026</footer></body></html>";
        let expected = Page {
            title: Some("The Guide & more".to_owned()),
            picture: None,
            text: "Guide\n\
                Read the intro (https://example.com/docs/intro.html), setup \
                and more.\n\
                Mail us (mailto:help@example.com) or see https://lexe.bot/.\n\
                © 2026"
                .to_owned(),
        };
        assert_eq!(page(html, &base), expected);
        assert_eq!(page("<p>Plain</p>", &base).title, None);
    }

    /// A page's picture is the first of its `og:image`, its `twitter:image`
    /// and its first JSON-LD `image` that is a web address once resolved,
    /// short enough; a mail has none.
    #[test]
    fn a_page_names_its_picture() {
        let base = Url::parse("https://shop.example/items/42?ref=a").unwrap();
        let picture = |head: &str| {
            let html = format!("<html><head>{head}</head><body>Hi</body>");
            let page = page(&html, &base);
            assert_eq!(page.text, "Hi", "{head}");
            page.picture
        };
        let og = "<meta property=\"og:image\" content=\"/img/og.jpg\">";
        let twitter = "<meta name=\"twitter:image\" \
                       content=\"https://cdn.example/t.png\" />";
        let ld = |json: &str| {
            format!("<script type=\"application/ld+json\">{json}</script>")
        };
        let product = ld(r#"{"@type": "Product", "name": "<b>Mug</b>",
            "image": ["ld.webp", "other.webp"]}"#);
        let graph = ld(r#"{"@graph": [{"@type": "WebPage"},
            {"@type": "Product", "image": {"url": "/g.jpg"}}]}"#);
        let long = format!("https://cdn.example/{}", "a".repeat(MAX_PICTURE));
        let long = format!("<meta property=\"og:image\" content=\"{long}\">");
        let script = "<meta property=\"og:image\" \
                      content=\"javascript:alert(1)\">";
        let not_content = "<meta property=\"og:image\" data-content=\"x.jpg\" \
                           content=\"/real.jpg\">";
        let at = |path: &str| Some(format!("https://shop.example{path}"));
        let cdn = Some("https://cdn.example/t.png".to_owned());
        let cases = [
            (format!("{product}{twitter}{og}"), at("/img/og.jpg")),
            (format!("{product}{twitter}"), cdn.clone()),
            (product.clone(), at("/items/ld.webp")),
            (graph, at("/g.jpg")),
            (format!("{script}{long}{product}"), at("/items/ld.webp")),
            (format!("{long}{twitter}"), cdn),
            (not_content.to_owned(), at("/real.jpg")),
            (ld("not json"), None),
            (
                "<meta name=\"description\" content=\"/d.jpg\">".to_owned(),
                None,
            ),
        ];
        for (head, expected) in cases {
            assert_eq!(picture(&head), expected, "{head}");
        }
        let longest = format!("/{}", "b".repeat(MAX_PICTURE - 21));
        let fits =
            format!("<meta property=\"og:image\" content=\"{longest}\">");
        assert_eq!(picture(&fits).unwrap().len(), MAX_PICTURE);
        assert_eq!(
            helpers::pass(&format!("{og}<p>Hi</p>"), None).picture,
            None
        );
    }
}
