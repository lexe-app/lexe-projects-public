//! Products the agent shows the user, by a call to its `show_products`
//! tool: a card of each, with its picture if it has one. The home keeps
//! the pictures as `show_pictures` keeps its own, and the call's result
//! says which it shows as that tool's does ([`Shown`]), by the products'
//! places.

use serde::Deserialize;
use serde_json::Value;

use crate::{
    log::{BlobRef, Part},
    pictures::{Pictures, Shown},
    text,
};

/// The products a call shows, each cleaned.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Products(pub Vec<Product>);

/// A product to show. Each label is a [`text::cut_label`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Product {
    pub name: String,
    /// Its own page, a [`text::web_link`], which its card opens.
    pub link: String,
    /// As its page shows it, with its currency.
    pub price: Option<String>,
    pub shop: Option<String>,
    /// The one fact that sets it apart.
    pub note: Option<String>,
    /// Its picture's address, as `show_pictures` takes one.
    pub picture: Option<String>,
}

#[derive(Deserialize)]
struct Input {
    products: Vec<InputProduct>,
}

#[derive(Deserialize)]
struct InputProduct {
    name: String,
    link: String,
    price: Option<String>,
    shop: Option<String>,
    note: Option<String>,
    picture: Option<String>,
}

impl Products {
    /// The name the model calls the tool by.
    pub const TOOL: &str = "show_products";
    pub const MAX_PRODUCTS: usize = 6;
    pub const MAX_NAME_CHARS: usize = 100;
    pub const MAX_PRICE_CHARS: usize = 24;
    pub const MAX_SHOP_CHARS: usize = 40;
    pub const MAX_NOTE_CHARS: usize = 120;

    /// The products that a call's `input`, JSON text, shows, read as the
    /// harness reads a call's text: to a JSON value first.
    pub fn parse(input: &str) -> Result<Self, String> {
        let input = serde_json::from_str::<Value>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        Self::from_value(input)
    }

    /// The products that a call's `input` shows, cleaned; or why it shows
    /// none, in words the model can act on. An empty label or picture is
    /// none, and a label over its bound is cut.
    pub fn from_value(input: Value) -> Result<Self, String> {
        let input = serde_json::from_value::<Input>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        let max = Self::MAX_PRODUCTS;
        if !(1..=max).contains(&input.products.len()) {
            return Err(format!("Give 1 to {max} products."));
        }
        let products = input.products.into_iter().zip(1..);
        let products = products.map(|(product, n)| Product::clean(product, n));
        products.collect::<Result<Vec<_>, _>>().map(Self)
    }

    /// Each product with its picture's blob if a call's result, `output`,
    /// shows it; or none unless the result pairs its blobs with the
    /// products' pictures ([`Shown::pair`]).
    pub fn pair<'a>(
        &'a self,
        output: &'a [Part],
    ) -> Option<Vec<(&'a Product, Option<&'a BlobRef>)>> {
        let pictured =
            |at: usize| self.0.get(at).is_some_and(|p| p.picture.is_some());
        let mut paired = Shown::pair(output, pictured)?.into_iter().peekable();
        let products = self.0.iter().enumerate().map(|(at, product)| {
            let blob = paired.next_if(|(shown, _)| *shown == at);
            (product, blob.map(|(_, blob)| blob))
        });
        Some(products.collect())
    }
}

impl Product {
    /// `input`, the `n`th product, cleaned; or why it can't be.
    fn clean(input: InputProduct, n: usize) -> Result<Self, String> {
        let label = |text: Option<&str>, max| text::cut_label(text?, max);
        let name = label(Some(&input.name), Products::MAX_NAME_CHARS)
            .ok_or_else(|| format!("Product {n} has no name."))?;
        let link = Pictures::address(
            Some(&input.link),
            &format!("Product {n}'s link"),
        )?
        .ok_or_else(|| format!("Product {n} has no link."))?;
        let picture = Pictures::address(
            input.picture.as_deref(),
            &format!("Product {n}'s picture"),
        )?;
        Ok(Self {
            name,
            link,
            price: label(input.price.as_deref(), Products::MAX_PRICE_CHARS),
            shop: label(input.shop.as_deref(), Products::MAX_SHOP_CHARS),
            note: label(input.note.as_deref(), Products::MAX_NOTE_CHARS),
            picture,
        })
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use serde_json::{Map, json};

    use super::*;
    use crate::ids::BlobHash;

    fn product(name: &str, picture: Option<&str>) -> Product {
        Product {
            name: name.to_owned(),
            link: format!("https://shop.example/{name}"),
            price: None,
            shop: None,
            note: None,
            picture: picture.map(str::to_owned),
        }
    }

    /// Each product is cleaned: each label as a label, cut if it is long,
    /// an empty one or an empty picture as none, and each address trimmed.
    #[test]
    fn products_are_cleaned() {
        let input = json!({ "products": [
            {
                "name": " Blue\nmug \u{202E}",
                "link": " https://shop.example/mug ",
                "price": "$12.00",
                "shop": "Mug\u{200F} Shop",
                "note": "Holds 350 ml",
                "picture": " https://cdn.example/mug.jpg ",
            },
            {
                "name": "a".repeat(101),
                "link": "http://shop.example/cup",
                "price": "1234567890 1234567890 1234",
                "shop": "",
                "note": " ",
                "picture": "",
            },
        ] });
        let expected = Products(vec![
            Product {
                name: "Blue mug".to_owned(),
                link: "https://shop.example/mug".to_owned(),
                price: Some("$12.00".to_owned()),
                shop: Some("Mug Shop".to_owned()),
                note: Some("Holds 350 ml".to_owned()),
                picture: Some("https://cdn.example/mug.jpg".to_owned()),
            },
            Product {
                name: format!("{}…", "a".repeat(99)),
                link: "http://shop.example/cup".to_owned(),
                price: Some("1234567890 1234567890 1…".to_owned()),
                shop: None,
                note: None,
                picture: None,
            },
        ]);
        assert_eq!(Products::parse(&input.to_string()), Ok(expected));
    }

    /// An input the tool wouldn't take says why, in words the model can act
    /// on.
    #[test]
    fn a_bad_input_says_why() {
        let one = |product: Value| json!({ "products": [product] });
        let mug = |more: Value| {
            let mut mug = json!({
                "name": "Mug",
                "link": "https://shop.example/mug",
            });
            mug.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            one(mug)
        };
        let not = |field: &str| {
            format!(
                "Product 1's {field} isn't an http or https address of at \
                 most 2000 characters."
            )
        };
        let seven = vec![mug(json!({}))["products"][0].clone(); 7];
        let cases = [
            (
                json!({ "products": [] }),
                "Give 1 to 6 products.".to_owned(),
            ),
            (
                json!({ "products": seven }),
                "Give 1 to 6 products.".to_owned(),
            ),
            (
                mug(json!({ "name": "\u{202E} " })),
                "Product 1 has no name.".to_owned(),
            ),
            (
                mug(json!({ "link": " " })),
                "Product 1 has no link.".to_owned(),
            ),
            (mug(json!({ "link": "shop.example/mug" })), not("link")),
            (
                mug(json!({ "link": "https://bank.example@evil.example/" })),
                not("link"),
            ),
            (
                mug(json!({ "picture": "file:///etc/passwd" })),
                not("picture"),
            ),
        ];
        for (input, why) in cases {
            assert_eq!(
                Products::from_value(input.clone()),
                Err(why),
                "{input}"
            );
        }
        for input in [
            one(json!({ "name": "Mug" })),
            mug(json!({ "price": 12 })),
            json!({ "products": "Mug" }),
        ] {
            let why = Products::from_value(input.clone()).unwrap_err();
            assert!(why.starts_with("Invalid arguments: "), "{input}");
        }
    }

    /// A result pairs its blobs with the pictures of the products its text
    /// says it shows; any other result pairs none.
    #[test]
    fn a_result_pairs_its_blobs_with_pictures() {
        let products = Products(vec![
            product("one", Some("https://cdn.example/1.jpg")),
            product("two", None),
            product("three", Some("https://cdn.example/3.jpg")),
            product("four", Some("https://cdn.example/4.jpg")),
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
        let [one, _, three, four] = &products.0[..] else {
            unreachable!()
        };

        let shown = json!({
            "shown": [1, 4],
            "not_shown": [{ "picture": 3, "why": "The site answered 404" }],
        });
        let (b1, b4) = (blob(1), blob(4));
        let expected = vec![
            (one, Some(&b1)),
            (&products.0[1], None),
            (three, None),
            (four, Some(&b4)),
        ];
        assert_eq!(products.pair(&output(shown, &[1, 4])), Some(expected));
        let none = products.0.iter().map(|p| (p, None)).collect::<Vec<_>>();
        let output_none = output(json!({ "shown": [] }), &[]);
        assert_eq!(products.pair(&output_none), Some(none));

        let mismatched = [
            output(json!({ "shown": [2] }), &[2]),
            output(json!({ "shown": [5] }), &[5]),
            output(json!({ "shown": [0] }), &[0]),
            output(json!({ "shown": [3, 1] }), &[3, 1]),
            output(json!({ "shown": [1, 3] }), &[1]),
            output(json!({ "shown": [] }), &[1]),
            output(json!("Shown"), &[]),
            Vec::new(),
        ];
        for output in mismatched {
            assert_eq!(products.pair(&output), None, "{output:?}");
        }
    }
}
