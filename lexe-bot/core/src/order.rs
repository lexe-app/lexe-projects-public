//! An order the agent shows the user, by a call to its `show_order` tool:
//! a card of where it stands, as the call found it.

use serde::Deserialize;
use serde_json::Value;

use crate::{pictures::Pictures, products::Products, text};

/// An order, cleaned. Each label is a [`text::cut_label`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Order {
    pub shop: String,
    pub stage: Stage,
    /// What was ordered, at most [`Order::MAX_ITEMS`].
    pub items: Vec<String>,
    /// The order's number at the shop.
    pub number: Option<String>,
    /// As the shop shows it, with its currency.
    pub total: Option<String>,
    /// When it was placed, as the shop words it.
    pub placed: Option<String>,
    pub carrier: Option<String>,
    /// The carrier's tracking number.
    pub tracking: Option<String>,
    /// When it arrives, or arrived, as the shop words it.
    pub arrives: Option<String>,
    /// The order's page or its tracking page, a [`text::web_link`].
    pub link: Option<String>,
}

/// Where an order stands.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Ordered,
    Shipped,
    OutForDelivery,
    Delivered,
    Delayed,
    Cancelled,
}

#[derive(Deserialize)]
struct Input {
    shop: String,
    stage: Stage,
    items: Option<Vec<String>>,
    number: Option<String>,
    total: Option<String>,
    placed: Option<String>,
    carrier: Option<String>,
    tracking: Option<String>,
    arrives: Option<String>,
    link: Option<String>,
}

impl Order {
    /// The name the model calls the tool by.
    pub const TOOL: &str = "show_order";
    pub const MAX_ITEMS: usize = 6;
    pub const MAX_ITEM_CHARS: usize = 100;
    /// The most characters of its number, carrier and tracking number.
    pub const MAX_ID_CHARS: usize = 60;
    /// The most characters of when it was placed and when it arrives.
    pub const MAX_WHEN_CHARS: usize = 40;

    /// The order that a call's `input`, JSON text, shows, read as the
    /// harness reads a call's text: to a JSON value first.
    pub fn parse(input: &str) -> Result<Self, String> {
        let input = serde_json::from_str::<Value>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        Self::from_value(input)
    }

    /// The order that a call's `input` shows, cleaned; or why it can't be,
    /// in words the model can act on. An empty label or link is none, and a
    /// label over its bound is cut.
    pub fn from_value(input: Value) -> Result<Self, String> {
        let input = serde_json::from_value::<Input>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        let label = |text: Option<&str>, max| text::cut_label(text?, max);
        let shop = label(Some(&input.shop), Products::MAX_SHOP_CHARS)
            .ok_or("The order has no shop.")?;

        let max = Self::MAX_ITEMS;
        let items = match input.items {
            None => Vec::new(),
            Some(items) if (1..=max).contains(&items.len()) => items,
            Some(_) => return Err(format!("Give 1 to {max} items.")),
        };
        let items = items.iter().zip(1..).map(|(item, n)| {
            label(Some(item), Self::MAX_ITEM_CHARS)
                .ok_or_else(|| format!("Item {n} is empty."))
        });
        let items = items.collect::<Result<Vec<_>, _>>()?;

        let (id, when) = (Self::MAX_ID_CHARS, Self::MAX_WHEN_CHARS);
        Ok(Self {
            shop,
            stage: input.stage,
            items,
            number: label(input.number.as_deref(), id),
            total: label(input.total.as_deref(), Products::MAX_PRICE_CHARS),
            placed: label(input.placed.as_deref(), when),
            carrier: label(input.carrier.as_deref(), id),
            tracking: label(input.tracking.as_deref(), id),
            arrives: label(input.arrives.as_deref(), when),
            link: Pictures::address(input.link.as_deref(), "The order's link")?,
        })
    }
}

#[cfg(test)]
mod test {
    use serde_json::json;

    use super::*;

    /// An order is cleaned: each label as a label, cut if it is long, and an
    /// empty one as none.
    #[test]
    fn an_order_is_cleaned() {
        let input = json!({
            "shop": " Mug\u{202E} Shop ",
            "stage": "out_for_delivery",
            "items": ["Blue mug", format!("{} mug", "Very ".repeat(25))],
            "number": "112-7\n3",
            "total": "$24.00",
            "placed": "Dec 3",
            "carrier": "",
            "tracking": " 1Z999 ",
            "arrives": "Today by 8 pm",
            "link": " https://shop.example/orders/1 ",
        });
        let expected = Order {
            shop: "Mug Shop".to_owned(),
            stage: Stage::OutForDelivery,
            items: vec![
                "Blue mug".to_owned(),
                format!("{}Very…", "Very ".repeat(19)),
            ],
            number: Some("112-7 3".to_owned()),
            total: Some("$24.00".to_owned()),
            placed: Some("Dec 3".to_owned()),
            carrier: None,
            tracking: Some("1Z999".to_owned()),
            arrives: Some("Today by 8 pm".to_owned()),
            link: Some("https://shop.example/orders/1".to_owned()),
        };
        assert_eq!(Order::parse(&input.to_string()), Ok(expected));

        let least = json!({ "shop": "Mug Shop", "stage": "delayed" });
        let order = Order::from_value(least).unwrap();
        assert_eq!((order.stage, order.items), (Stage::Delayed, vec![]));
    }

    /// An input the tool wouldn't take says why, in words the model can act
    /// on.
    #[test]
    fn a_bad_input_says_why() {
        let order = |more: Value| {
            let mut input = json!({ "shop": "Mug Shop", "stage": "shipped" });
            input
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            Order::from_value(input)
        };
        let seven = vec!["Mug"; 7];
        let cases = [
            (json!({ "shop": " " }), "The order has no shop."),
            (json!({ "items": [] }), "Give 1 to 6 items."),
            (json!({ "items": seven }), "Give 1 to 6 items."),
            (json!({ "items": ["Mug", "\u{200B}"] }), "Item 2 is empty."),
            (
                json!({ "link": "javascript:alert(1)" }),
                "The order's link isn't an http or https address of at \
                 most 2000 characters.",
            ),
        ];
        for (more, why) in cases {
            assert_eq!(order(more.clone()), Err(why.to_owned()), "{more}");
        }
        for more in [
            json!({ "stage": "returned" }),
            json!({ "stage": "Shipped" }),
            json!({ "shop": null }),
            json!({ "items": "Mug" }),
        ] {
            let why = order(more.clone()).unwrap_err();
            assert!(why.starts_with("Invalid arguments: "), "{more}: {why}");
        }
    }
}
