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
    /// What it shows, as a [`text::cut_label`].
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
    /// is none, and a caption over [`Self::MAX_CAPTION_CHARS`] is cut.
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
    /// with its blob; or none unless [`Shown::pair`] pairs at least one.
    pub fn pair<'a>(
        &'a self,
        output: &'a [Part],
    ) -> Option<Vec<(&'a Picture, &'a BlobRef)>> {
        let paired = Shown::pair(output, |at| at < self.0.len())?;
        let pictures = paired.into_iter().map(|(at, blob)| (&self.0[at], blob));
        Some(pictures.collect::<Vec<_>>()).filter(|p| !p.is_empty())
    }

    /// `text`, an address in a call's input, trimmed, or none if it is
    /// empty; or why it isn't a [`text::web_link`] of at most
    /// [`Self::MAX_ADDRESS_CHARS`], `what` naming it.
    pub(crate) fn address(
        text: Option<&str>,
        what: &str,
    ) -> Result<Option<String>, String> {
        let max = Self::MAX_ADDRESS_CHARS;
        match text.map(str::trim).filter(|text| !text.is_empty()) {
            None => Ok(None),
            Some(text)
                if text.chars().count() <= max && text::web_link(text) =>
                Ok(Some(text.to_owned())),
            Some(_) => Err(format!(
                "{what} isn't an http or https address of at most {max} \
                 characters."
            )),
        }
    }
}

impl Shown {
    /// The places, from 0, that a call's result, `output`, shows pictures
    /// of, in order, each with its blob; or none unless its text, first,
    /// says which ([`Shown`]), each once and in order and one that
    /// `pictured` says the call gave a picture, and a blob follows for
    /// each, and nothing else.
    pub fn pair(
        output: &[Part],
        pictured: impl Fn(usize) -> bool,
    ) -> Option<Vec<(usize, &BlobRef)>> {
        let [Part::Text { text }, blobs @ ..] = output else {
            return None;
        };
        let Self { shown, .. } = serde_json::from_str(text).ok()?;
        let in_order = shown.windows(2).all(|pair| pair[0] < pair[1]);
        if !in_order || shown.len() != blobs.len() {
            return None;
        }
        let paired = shown.iter().zip(blobs).map(|(n, part)| {
            let at = n.checked_sub(1).filter(|at| pictured(*at))?;
            match part {
                Part::Blob { blob } => Some((at, blob)),
                _ => None,
            }
        });
        paired.collect()
    }

    /// Each of a call's `cards`, in order, with its picture's blob if the
    /// call's result, `output`, shows it; or none unless the result pairs
    /// its blobs with pictures of the cards that `pictured` says have one
    /// ([`Self::pair`]).
    pub fn pair_cards<'a, T>(
        cards: &'a [T],
        output: &'a [Part],
        pictured: impl Fn(&T) -> bool,
    ) -> Option<Vec<(&'a T, Option<&'a BlobRef>)>> {
        let pictured = |at: usize| cards.get(at).is_some_and(&pictured);
        let mut paired = Self::pair(output, pictured)?.into_iter().peekable();
        let cards = cards.iter().enumerate().map(|(at, card)| {
            let blob = paired.next_if(|(shown, _)| *shown == at);
            (card, blob.map(|(_, blob)| blob))
        });
        Some(cards.collect())
    }
}

impl Picture {
    /// `input`, the `n`th picture, cleaned; or why it can't be.
    fn clean(input: InputPicture, n: usize) -> Result<Self, String> {
        let url =
            Pictures::address(Some(&input.url), &format!("Picture {n}'s url"))?
                .ok_or_else(|| format!("Picture {n} has no url."))?;
        let link = Pictures::address(
            input.link.as_deref(),
            &format!("Picture {n}'s link"),
        )?;
        let caption = input.caption.as_deref().and_then(|caption| {
            text::cut_label(caption, Pictures::MAX_CAPTION_CHARS)
        });
        Ok(Self { url, caption, link })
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

    /// Each picture is cleaned: a caption as a label, cut if it is long, an
    /// empty caption or link as none, and each address trimmed.
    #[test]
    fn pictures_are_cleaned() {
        let long = format!("{} mug", "Very ".repeat(16));
        let input = json!({ "pictures": [
            {
                "url": " https://shop.example/mug.jpg ",
                "caption": " Blue\nmug \u{202E}",
                "link": "https://shop.example/mug",
            },
            { "url": "http://shop.example/cup.png", "caption": " ", "link": "" },
            { "url": "https://shop.example/a.webp", "caption": null },
            { "url": "https://shop.example/b.png", "caption": long },
        ] });
        let cut = format!("{}Very…", "Very ".repeat(15));
        let expected = Pictures(vec![
            picture(
                "https://shop.example/mug.jpg",
                Some("Blue mug"),
                Some("https://shop.example/mug"),
            ),
            picture("http://shop.example/cup.png", None, None),
            picture("https://shop.example/a.webp", None, None),
            picture("https://shop.example/b.png", Some(&cut), None),
        ]);
        assert_eq!(cut.chars().count(), 80);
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
