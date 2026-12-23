//! Places the agent shows the user, by a call to its `show_places` tool: a
//! card of each, with its picture if it has one, kept and paired as
//! `show_products`' are ([`Shown::pair_cards`]). A card's map link is the
//! client's own, made from the place's name and address, so no address of
//! the model's opens a map.

use serde::Deserialize;
use serde_json::Value;

use crate::{
    log::{BlobRef, Part},
    pictures::{Pictures, Shown},
    text,
};

/// The places a call shows, each cleaned.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Places(pub Vec<Place>);

/// A place to show. Each label is a [`text::cut_label`], as its page words
/// it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Place {
    pub name: String,
    /// What kind of place it is, in a few words, as "Tennis courts".
    pub kind: Option<String>,
    pub address: Option<String>,
    pub rating: Option<Rating>,
    /// Its hours as its page says them, as "Lights until 10 PM". Nothing
    /// reckons from them whether it is open.
    pub hours: Option<String>,
    /// Why it fits what the user asked.
    pub note: Option<String>,
    /// The page its values came from, a [`text::web_link`].
    pub link: Option<String>,
    /// Its picture's address, as `show_pictures` takes one.
    pub picture: Option<String>,
}

/// A place's rating on a page, out of 5.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rating {
    /// The rating to one decimal, in tenths: 45 is 4.5.
    pub tenths: u8,
    /// Whose rating it is, as "Rate It".
    pub by: String,
    /// How many ratings it is of.
    pub count: Option<u32>,
}

#[derive(Deserialize)]
struct Input {
    places: Vec<InputPlace>,
}

#[derive(Deserialize)]
struct InputPlace {
    name: String,
    kind: Option<String>,
    address: Option<String>,
    rating: Option<InputRating>,
    hours: Option<String>,
    note: Option<String>,
    link: Option<String>,
    picture: Option<String>,
}

#[derive(Deserialize)]
struct InputRating {
    score: f64,
    by: String,
    count: Option<u32>,
}

impl Places {
    /// The name the model calls the tool by.
    pub const TOOL: &str = "show_places";
    pub const MAX_PLACES: usize = 6;
    pub const MAX_NAME_CHARS: usize = 100;
    pub const MAX_KIND_CHARS: usize = 40;
    pub const MAX_ADDRESS_CHARS: usize = 120;
    pub const MAX_BY_CHARS: usize = 40;
    pub const MAX_HOURS_CHARS: usize = 80;
    pub const MAX_NOTE_CHARS: usize = 120;
    /// The highest rating.
    pub const MAX_SCORE: f64 = 5.0;

    /// The places that a call's `input`, JSON text, shows, read as the
    /// harness reads a call's text: to a JSON value first.
    pub fn parse(input: &str) -> Result<Self, String> {
        let input = serde_json::from_str::<Value>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        Self::from_value(input)
    }

    /// The places that a call's `input` shows, cleaned; or why it shows
    /// none, in words the model can act on. An empty label, link or picture
    /// is none, and a label over its bound is cut.
    pub fn from_value(input: Value) -> Result<Self, String> {
        let input = serde_json::from_value::<Input>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        let max = Self::MAX_PLACES;
        if !(1..=max).contains(&input.places.len()) {
            return Err(format!("Give 1 to {max} places."));
        }
        let places = input.places.into_iter().zip(1..);
        let places = places.map(|(place, n)| Place::clean(place, n));
        places.collect::<Result<Vec<_>, _>>().map(Self)
    }

    /// Each place with its picture's blob if a call's result, `output`,
    /// shows it; or none unless the result pairs its blobs with the places'
    /// pictures ([`Shown::pair_cards`]).
    pub fn pair<'a>(
        &'a self,
        output: &'a [Part],
    ) -> Option<Vec<(&'a Place, Option<&'a BlobRef>)>> {
        Shown::pair_cards(&self.0, output, |p| p.picture.is_some())
    }
}

impl Place {
    /// `input`, the `n`th place, cleaned; or why it can't be.
    fn clean(input: InputPlace, n: usize) -> Result<Self, String> {
        let label = |text: Option<&str>, max| text::cut_label(text?, max);
        let name = label(Some(&input.name), Places::MAX_NAME_CHARS)
            .ok_or_else(|| format!("Place {n} has no name."))?;
        let rating = input
            .rating
            .map(|rating| Rating::clean(rating, n))
            .transpose()?;
        let link = Pictures::address(
            input.link.as_deref(),
            &format!("Place {n}'s link"),
        )?;
        let picture = Pictures::address(
            input.picture.as_deref(),
            &format!("Place {n}'s picture"),
        )?;
        Ok(Self {
            name,
            kind: label(input.kind.as_deref(), Places::MAX_KIND_CHARS),
            address: label(input.address.as_deref(), Places::MAX_ADDRESS_CHARS),
            rating,
            hours: label(input.hours.as_deref(), Places::MAX_HOURS_CHARS),
            note: label(input.note.as_deref(), Places::MAX_NOTE_CHARS),
            link,
            picture,
        })
    }
}

impl Rating {
    /// `input`, the `n`th place's rating, cleaned; or why it can't be.
    fn clean(input: InputRating, n: usize) -> Result<Self, String> {
        let max = Places::MAX_SCORE;
        if !(0.0..=max).contains(&input.score) {
            return Err(format!("Place {n}'s rating isn't from 0 to {max}."));
        }
        let by = text::cut_label(&input.by, Places::MAX_BY_CHARS)
            .ok_or_else(|| format!("Place {n}'s rating doesn't say whose."))?;
        // At most 50, as the score is at most 5.
        let tenths = (input.score * 10.0).round() as u8;
        Ok(Self {
            tenths,
            by,
            count: input.count,
        })
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use serde_json::{Map, json};

    use super::*;
    use crate::ids::BlobHash;

    fn place(name: &str, picture: Option<&str>) -> Place {
        Place {
            name: name.to_owned(),
            kind: None,
            address: None,
            rating: None,
            hours: None,
            note: None,
            link: None,
            picture: picture.map(str::to_owned),
        }
    }

    /// Each place is cleaned: each label as a label, cut if it is long, an
    /// empty one, link or picture as none, each address trimmed, and a
    /// rating to one decimal.
    #[test]
    fn places_are_cleaned() {
        let input = json!({ "places": [
            {
                "name": " Harbor Park\nCourts \u{202E}",
                "kind": "Tennis courts",
                "address": "12 Quay Street,\u{200F} Bayview",
                "rating": { "score": 4.46, "by": " Rate\nIt ", "count": 120 },
                "hours": "Lights until 10 PM",
                "note": "Six lit courts, free",
                "link": " https://rate.example/harbor-park ",
                "picture": " https://cdn.example/courts.jpg ",
            },
            {
                "name": "a".repeat(101),
                "kind": "",
                "address": " ",
                "rating": { "score": 0, "by": "Rate It" },
                "link": "",
                "picture": "",
            },
            { "name": "Elm Courts", "rating": { "score": 5, "by": "b".repeat(41) } },
        ] });
        let expected = Places(vec![
            Place {
                name: "Harbor Park Courts".to_owned(),
                kind: Some("Tennis courts".to_owned()),
                address: Some("12 Quay Street, Bayview".to_owned()),
                rating: Some(Rating {
                    tenths: 45,
                    by: "Rate It".to_owned(),
                    count: Some(120),
                }),
                hours: Some("Lights until 10 PM".to_owned()),
                note: Some("Six lit courts, free".to_owned()),
                link: Some("https://rate.example/harbor-park".to_owned()),
                picture: Some("https://cdn.example/courts.jpg".to_owned()),
            },
            Place {
                rating: Some(Rating {
                    tenths: 0,
                    by: "Rate It".to_owned(),
                    count: None,
                }),
                ..place(&format!("{}…", "a".repeat(99)), None)
            },
            Place {
                rating: Some(Rating {
                    tenths: 50,
                    by: format!("{}…", "b".repeat(39)),
                    count: None,
                }),
                ..place("Elm Courts", None)
            },
        ]);
        assert_eq!(Places::parse(&input.to_string()), Ok(expected));
    }

    /// An input the tool wouldn't take says why, in words the model can act
    /// on.
    #[test]
    fn a_bad_input_says_why() {
        let courts = |more: Value| {
            let mut courts = json!({ "name": "Elm Courts" });
            courts
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            json!({ "places": [courts] })
        };
        let not = |field: &str| {
            format!(
                "Place 1's {field} isn't an http or https address of at most \
                 2000 characters."
            )
        };
        let rated = |score: f64| {
            courts(json!({ "rating": { "score": score, "by": "Rate It" } }))
        };
        let out_of = "Place 1's rating isn't from 0 to 5.".to_owned();
        let seven = vec![json!({ "name": "Elm Courts" }); 7];
        let cases = [
            (json!({ "places": [] }), "Give 1 to 6 places.".to_owned()),
            (json!({ "places": seven }), "Give 1 to 6 places.".to_owned()),
            (
                courts(json!({ "name": "\u{202E} " })),
                "Place 1 has no name.".to_owned(),
            ),
            (courts(json!({ "link": "rate.example/elm" })), not("link")),
            (
                courts(json!({ "link": "https://bank.example@evil.example/" })),
                not("link"),
            ),
            (
                courts(json!({ "picture": "file:///etc/passwd" })),
                not("picture"),
            ),
            (rated(5.01), out_of.clone()),
            (rated(-0.1), out_of),
            (
                courts(json!({ "rating": { "score": 4, "by": " " } })),
                "Place 1's rating doesn't say whose.".to_owned(),
            ),
        ];
        for (input, why) in cases {
            assert_eq!(Places::from_value(input.clone()), Err(why), "{input}");
        }
        for input in [
            json!({ "places": [{ "kind": "Tennis courts" }] }),
            courts(json!({ "rating": 4.5 })),
            courts(json!({ "rating": { "score": 4.5 } })),
            courts(
                json!({ "rating": { "score": 4, "by": "Rate It", "count": -1 } }),
            ),
            json!({ "places": "Elm Courts" }),
        ] {
            let why = Places::from_value(input.clone()).unwrap_err();
            assert!(why.starts_with("Invalid arguments: "), "{input}");
        }
    }

    /// A result pairs its blobs with the pictures of the places its text
    /// says it shows; any other result pairs none.
    #[test]
    fn a_result_pairs_its_blobs_with_pictures() {
        let places = Places(vec![
            place("one", Some("https://cdn.example/1.jpg")),
            place("two", None),
            place("three", Some("https://cdn.example/3.jpg")),
        ]);
        let blob = |n: u8| BlobRef {
            hash: BlobHash::from_array([n; 32]),
            name: Some(format!("picture-{n}.jpg")),
            media_type: "image/jpeg".to_owned(),
            size: 1000,
            rest: Map::new(),
        };
        let output = |shown: Value, ns: &[u8]| {
            let text = Part::Text {
                text: shown.to_string(),
            };
            let blobs = ns.iter().map(|n| Part::Blob { blob: blob(*n) });
            [text].into_iter().chain(blobs).collect::<Vec<_>>()
        };
        let [one, two, three] = &places.0[..] else {
            unreachable!()
        };

        let b3 = blob(3);
        let shown = json!({
            "shown": [3],
            "not_shown": [{ "picture": 1, "why": "The site answered 404" }],
        });
        let expected = vec![(one, None), (two, None), (three, Some(&b3))];
        assert_eq!(places.pair(&output(shown, &[3])), Some(expected));
        for output in [
            output(json!({ "shown": [2] }), &[2]),
            output(json!({ "shown": [3] }), &[]),
            output(json!("Shown"), &[]),
        ] {
            assert_eq!(places.pair(&output), None, "{output:?}");
        }
    }
}
