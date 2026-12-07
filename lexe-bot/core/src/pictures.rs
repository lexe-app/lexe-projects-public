//! Pictures the agent shows the user, by a call to its `show_pictures`
//! tool. A call's input is the model's and its result the home's, so the
//! tool and the clients read both alike, and a client shows a picture only
//! where the result pairs one of its blobs with one of the input's
//! pictures.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    log::{BlobRef, Part},
    text,
};

/// The pictures a call asks to show, each cleaned.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pictures(pub Vec<Picture>);

/// A picture to show: where it is, and the caption and link it shows with.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Picture {
    /// Its `http` or `https` address.
    pub url: String,
    /// What it shows, as a [`text::label`].
    pub caption: Option<String>,
    /// The page a tap on it opens, a [`text::web_link`].
    pub link: Option<String>,
}

/// What a call's result says of its pictures, as its text: what the model
/// reads, and what a client pairs the result's blobs by.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    /// The pictures shown, by their places in the call's `pictures`, from
    /// 1, in order. The result's blobs follow its text in the same order,
    /// one for each.
    pub shown: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_shown: Vec<NotShown>,
}

/// A picture of a call that isn't shown.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NotShown {
    /// Its place in the call's `pictures`, from 1.
    pub picture: usize,
    /// Why, in a few words.
    pub why: String,
}

#[derive(Deserialize)]
struct Input {
    pictures: Vec<InputPicture>,
}

#[derive(Deserialize)]
struct InputPicture {
    url: String,
    caption: Option<String>,
    link: Option<String>,
}

impl Pictures {
    /// The name the model calls the tool by.
    pub const TOOL: &str = "show_pictures";
    pub const MAX_PICTURES: usize = 6;
    pub const MAX_CAPTION_CHARS: usize = 80;
    /// The longest address of a picture, or of its link.
    pub const MAX_ADDRESS_CHARS: usize = 2000;

    /// The pictures that a call's `input`, JSON text, asks to show, read as
    /// the harness reads a call's text: to a JSON value first.
    pub fn parse(input: &str) -> Result<Self, String> {
        let input = serde_json::from_str::<Value>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        Self::from_value(input)
    }

    /// The pictures that a call's `input` asks to show, cleaned; or why it
    /// asks none, in words the model can act on. An empty caption or link
    /// is none.
    pub fn from_value(input: Value) -> Result<Self, String> {
        let input = serde_json::from_value::<Input>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        let max = Self::MAX_PICTURES;
        if !(1..=max).contains(&input.pictures.len()) {
            return Err(format!("Give 1 to {max} pictures."));
        }
        let pictures = input.pictures.into_iter().zip(1..);
        let pictures = pictures.map(|(picture, n)| Picture::clean(picture, n));
        pictures.collect::<Result<Vec<_>, _>>().map(Self)
    }

    /// The pictures that a call's result, `output`, shows, in order, each
    /// with its blob; or none unless the result pairs them with these: its
    /// text, first, says which ([`Shown`]), at least one, each once and in
    /// order, and a blob follows for each, and nothing else.
    pub fn pair<'a>(
        &'a self,
        output: &'a [Part],
    ) -> Option<Vec<(&'a Picture, &'a BlobRef)>> {
        let [Part::Text { text }, blobs @ ..] = output else {
            return None;
        };
        let Shown { shown, .. } = serde_json::from_str(text).ok()?;
        let in_order = shown.windows(2).all(|pair| pair[0] < pair[1]);
        if shown.is_empty() || !in_order || shown.len() != blobs.len() {
            return None;
        }
        let blobs = blobs.iter().map(|part| match part {
            Part::Blob { blob } => Some(blob),
            _ => None,
        });
        let pictures = shown.iter().map(|n| self.0.get(n.checked_sub(1)?));
        pictures
            .zip(blobs)
            .map(|(p, blob)| Some((p?, blob?)))
            .collect()
    }
}

impl Picture {
    /// `input`, the `n`th picture, cleaned; or why it can't be.
    fn clean(input: InputPicture, n: usize) -> Result<Self, String> {
        // An address given, trimmed, unless it is empty.
        let address = |text: Option<String>, field: &str| {
            let text = text.as_deref().map(str::trim);
            match text.filter(|text| !text.is_empty()) {
                None => Ok(None),
                Some(text) if helpers::is_address(text) =>
                    Ok(Some(text.to_owned())),
                Some(_) => Err(helpers::not_address(n, field)),
            }
        };
        let url = address(Some(input.url), "url")?
            .ok_or_else(|| format!("Picture {n} has no url."))?;
        let link = address(input.link, "link")?;

        let max = Pictures::MAX_CAPTION_CHARS;
        let caption = input.caption.as_deref();
        let caption =
            caption.and_then(|caption| text::label(caption, usize::MAX));
        if caption.as_ref().is_some_and(|c| c.chars().count() > max) {
            return Err(format!(
                "Picture {n}'s caption is over {max} characters."
            ));
        }
        Ok(Self { url, caption, link })
    }
}

mod helpers {
    use super::*;

    /// Whether `text` is a [`text::web_link`] of at most
    /// [`Pictures::MAX_ADDRESS_CHARS`].
    pub(super) fn is_address(text: &str) -> bool {
        text.chars().count() <= Pictures::MAX_ADDRESS_CHARS
            && text::web_link(text)
    }

    /// Why the `n`th picture's `field` isn't an address.
    pub(super) fn not_address(n: usize, field: &str) -> String {
        let max = Pictures::MAX_ADDRESS_CHARS;
        format!(
            "Picture {n}'s {field} isn't an http or https address of at \
             most {max} characters."
        )
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use serde_json::{Map, json};

    use super::*;
    use crate::ids::BlobHash;

    fn picture(
        url: &str,
        caption: Option<&str>,
        link: Option<&str>,
    ) -> Picture {
        Picture {
            url: url.to_owned(),
            caption: caption.map(str::to_owned),
            link: link.map(str::to_owned),
        }
    }

    /// Each picture is cleaned: a caption as a label, an empty caption or
    /// link as none, and each address trimmed.
    #[test]
    fn pictures_are_cleaned() {
        let input = json!({ "pictures": [
            {
                "url": " https://shop.example/mug.jpg ",
                "caption": " Blue\nmug \u{202E}",
                "link": "https://shop.example/mug",
            },
            { "url": "http://shop.example/cup.png", "caption": " ", "link": "" },
            { "url": "https://shop.example/a.webp", "caption": null },
        ] });
        let expected = Pictures(vec![
            picture(
                "https://shop.example/mug.jpg",
                Some("Blue mug"),
                Some("https://shop.example/mug"),
            ),
            picture("http://shop.example/cup.png", None, None),
            picture("https://shop.example/a.webp", None, None),
        ]);
        assert_eq!(Pictures::parse(&input.to_string()), Ok(expected));
    }

    /// An input the tool wouldn't take says why, in words the model can act
    /// on.
    #[test]
    fn a_bad_input_says_why() {
        let one = |picture: Value| json!({ "pictures": [picture] });
        let long = format!("https://shop.example/{}", "a".repeat(2000));
        let link = |link: &str| {
            one(json!({ "url": "https://shop.example/a.jpg", "link": link }))
        };
        let not = |field: &str| {
            format!(
                "Picture 1's {field} isn't an http or https address of at \
                 most 2000 characters."
            )
        };
        let seven = vec![json!({ "url": "https://shop.example/a.jpg" }); 7];
        let cases = [
            (
                json!({ "pictures": [] }),
                "Give 1 to 6 pictures.".to_owned(),
            ),
            (
                json!({ "pictures": seven }),
                "Give 1 to 6 pictures.".to_owned(),
            ),
            (
                one(json!({ "url": " " })),
                "Picture 1 has no url.".to_owned(),
            ),
            (one(json!({ "url": "javascript:alert(1)" })), not("url")),
            (one(json!({ "url": "file:///etc/passwd" })), not("url")),
            (one(json!({ "url": long })), not("url")),
            (link("https://bank.example@evil.example/"), not("link")),
            (link("mailto:a@shop.example"), not("link")),
            (
                one(json!({
                    "url": "https://shop.example/a.jpg",
                    "caption": "c".repeat(81),
                })),
                "Picture 1's caption is over 80 characters.".to_owned(),
            ),
        ];
        for (input, why) in cases {
            assert_eq!(
                Pictures::from_value(input.clone()),
                Err(why),
                "{input}"
            );
        }
        let missing = Pictures::from_value(json!({ "pictures": [{}] }));
        assert!(missing.unwrap_err().starts_with("Invalid arguments: "));
    }

    /// A result pairs its blobs with the pictures its text says it shows;
    /// any other result pairs none.
    #[test]
    fn a_result_pairs_its_blobs_with_pictures() {
        let pictures = Pictures(vec![
            picture("https://a.example/1.jpg", Some("One"), None),
            picture("https://a.example/2.jpg", Some("Two"), None),
            picture("https://a.example/3.jpg", None, None),
        ]);
        let blob = |n: u8| BlobRef {
            hash: BlobHash::from_array([n; 32]),
            name: Some(format!("picture-{n}.jpg")),
            media_type: "image/jpeg".to_owned(),
            size: 1000,
            rest: Map::new(),
        };
        let text = |shown: Value| Part::Text {
            text: shown.to_string(),
        };
        let blobs = |ns: &[u8]| {
            ns.iter()
                .map(|n| Part::Blob { blob: blob(*n) })
                .collect::<Vec<_>>()
        };
        let output =
            |shown: Value, ns: &[u8]| [vec![text(shown)], blobs(ns)].concat();

        let shown = json!({
            "shown": [1, 3],
            "not_shown": [{ "picture": 2, "why": "The site answered 404" }],
        });
        let paired = output(shown, &[1, 3]);
        let (one, three) = (blob(1), blob(3));
        let expected = vec![(&pictures.0[0], &one), (&pictures.0[2], &three)];
        assert_eq!(pictures.pair(&paired), Some(expected));

        let mismatched = [
            output(json!({ "shown": [1, 3] }), &[1]),
            output(json!({ "shown": [1] }), &[1, 3]),
            output(json!({ "shown": [3, 1] }), &[3, 1]),
            output(json!({ "shown": [1, 1] }), &[1, 1]),
            output(json!({ "shown": [0] }), &[1]),
            output(json!({ "shown": [4] }), &[1]),
            output(json!({ "shown": [] }), &[]),
            output(json!("Shown"), &[1]),
            [blobs(&[1]), vec![text(json!({ "shown": [1] }))]].concat(),
            [
                output(json!({ "shown": [1] }), &[1]),
                vec![text(json!("x"))],
            ]
            .concat(),
            Vec::new(),
        ];
        for output in mismatched {
            assert_eq!(pictures.pair(&output), None, "{output:?}");
        }
    }
}
