//! Tools for showing products, places and orders as cards. The tools and
//! clients use the same input types ([`Products`], [`Places`], [`Order`]).
//! A [`Keeper`] fetches pictures for both products and places.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use lexe_bot_agent::{
    computer::ComputerError,
    tools::{Tool, ToolContext, ToolError, args},
};
use lexe_bot_core::{
    ids::NodeId,
    log::{Gate, Mode, RecordRef},
    order::Order,
    pictures::{NotShown, Shown},
    places::Places,
    products::Products,
};
use serde_json::{Value, json};

use crate::pictures::{Keeper, Unshown};

#[cfg(test)]
mod test;

/// The tools that show cards.
pub fn tools(keeper: Arc<Keeper>) -> [Arc<dyn Tool>; 3] {
    [
        Arc::new(ShowProducts::new(keeper.clone())),
        Arc::new(ShowPlaces { keeper }),
        Arc::new(ShowOrder),
    ]
}

/// Shows the user products, each a card with its picture.
pub(crate) struct ShowProducts {
    keeper: Arc<Keeper>,
    /// The links of the products shown in each chat, by its root node,
    /// since the user's message kept with them.
    shown: Mutex<HashMap<NodeId, (Option<RecordRef>, HashSet<String>)>>,
}

/// Shows the user places to go, each a card with its picture.
struct ShowPlaces {
    keeper: Arc<Keeper>,
}

/// Shows the user an order: where it stands, and what it holds.
pub(crate) struct ShowOrder;

impl ShowProducts {
    const DESCRIPTION: &str = "Show the user 1 to 6 products as cards, \
        each with its name and its own page, and its price, shop, picture \
        and a note on what sets it apart where its page shows them. The \
        user sees a row of cards, each opening its page; you don't see the \
        pictures. The result says whose pictures were shown, by the \
        products' places from 1, and why any weren't; each product shows, \
        with its picture or without.";
    const GUIDELINES: &[&str] = &[
        "Show products to compare with show_products. On a card, from \
         show_products or show_order, every value comes from a page or a \
         mail read in this chat, never from memory, and a value none \
         showed is left out.",
        "A card shows what it holds, so your reply doesn't repeat it: after \
         products, say which you would take and why. Show a set of products \
         once, in one show_products call. The cards are the list the user \
         asked for, with their pictures or without, so never list the same \
         products again as text or a table. The user can't answer on a \
         card; to ask, use ask_user.",
    ];

    pub(crate) fn new(keeper: Arc<Keeper>) -> Self {
        Self {
            keeper,
            shown: Mutex::default(),
        }
    }

    /// Fails a call in `chat` that shows a product, by its link, that a
    /// card there showed since the user's `message`, naming each such
    /// product.
    fn check_once(
        &self,
        chat: Option<NodeId>,
        message: Option<RecordRef>,
        products: &Products,
    ) -> Result<(), ToolError> {
        let Some(chat) = chat else {
            return Ok(());
        };
        let shown = self.shown.lock().unwrap();
        let Some((_, links)) =
            shown.get(&chat).filter(|(made, _)| *made == message)
        else {
            return Ok(());
        };
        let again = products
            .0
            .iter()
            .filter(|p| links.contains(&p.link))
            .map(|p| format!("\"{}\"", p.name))
            .collect::<Vec<_>>();
        if again.is_empty() {
            return Ok(());
        }
        let again = again.join(", ");
        Err(ToolError::Failed(format!(
            "Not shown: a card already shows {again} since the user's latest \
             message, and they see it. Show only products no card has shown, \
             and don't list these again in your message."
        )))
    }

    /// Keeps the links of `products`, shown in `chat` after the user's
    /// `message`, for [`Self::check_once`].
    fn shown_once(
        &self,
        chat: Option<NodeId>,
        message: Option<RecordRef>,
        products: &Products,
    ) {
        let Some(chat) = chat else {
            return;
        };
        let mut shown = self.shown.lock().unwrap();
        let (made, links) = shown.entry(chat).or_default();
        if *made != message {
            *made = message;
            links.clear();
        }
        links.extend(products.0.iter().map(|p| p.link.clone()));
    }
}

/// Attach the pictures to the call, numbered by card from 1. Even if
/// the computer is unavailable, the cards still show without pictures.
async fn show_pictures<'a>(
    keeper: &Keeper,
    cx: &mut ToolContext<'_>,
    pictures: impl Iterator<Item = Option<&'a str>>,
) -> Result<Shown, ToolError> {
    let pictures = pictures
        .zip(1..)
        .filter_map(|(url, n)| Some((n, url?)))
        .collect::<Vec<_>>();

    // Cards without pictures fetch nothing, so need no computer.
    if pictures.is_empty() {
        return Ok(Shown::default());
    }
    let shown = keeper.show_all(cx.computer(), pictures.iter().copied());
    let (mut shown, blobs) = match shown.await {
        Err(ToolError::Computer(ComputerError::Unavailable)) => {
            let why = Unshown::Unavailable.to_string();
            let not_shown = pictures.iter().map(|&(picture, _)| NotShown {
                picture,
                why: why.clone(),
            });
            let shown = Shown {
                shown: Vec::new(),
                not_shown: not_shown.collect(),
            };
            (shown, Vec::new())
        }
        shown => shown?,
    };
    // A picture's failure reads as the card's, so say the card shows.
    for not_shown in &mut shown.not_shown {
        let why = &not_shown.why;
        not_shown.why = format!("The card shows without it: {why}");
    }
    for blob in blobs {
        cx.give(blob);
    }
    Ok(shown)
}

impl ShowPlaces {
    const DESCRIPTION: &str = "Show the user 1 to 6 places as cards under \
        your reply. Each card shows the name and can include the kind of \
        place, rating, hours, address, picture, source page and a note on \
        why it fits. An address adds a map link. You don't see the \
        pictures. The result numbers pictures by card from 1 and says \
        which were shown and why any failed. The cards still show \
        without pictures.";
    const GUIDELINES: &[&str] = &[
        "When the user asks for places to go, including local options \
         without a booking, recommend places and say why in a standalone \
         reply. Then call show_places for the supported choices even \
         without ratings or pictures.",
        "Read a public page for each place. Use search snippets only to \
         find pages to read. Prefer the venue's own page or an official \
         schedule. Verify hours and exceptions for the exact venue on \
         the requested date. Apply a schedule only to venues it lists. \
         Use only facts from pages read in this chat.",
        "Give a rating and name its source only if a page you read \
         supports both for that place. Use a relevant photo of the place \
         or omit the picture.",
    ];
}

impl ShowOrder {
    /// What the model reads of a call that showed its card.
    const SHOWN: &str = "The user sees the order's card.";
    const DESCRIPTION: &str = "Show the user one order as a card: its shop, \
        its stage, and what its pages or mails say of it, such as its \
        items, number, total, carrier, tracking number, when it was placed \
        and when it arrives, with a link to the order's or its tracking \
        page. The card shows the order as it stands now; for news of it, \
        call again.";
    const GUIDELINES: &[&str] = &[
        "Show an order with show_order when the user asks after one, or a \
         mail or page read in this chat tells of one.",
    ];
}

#[async_trait]
impl Tool for ShowProducts {
    fn name(&self) -> &str {
        Products::TOOL
    }

    fn description(&self) -> &str {
        Self::DESCRIPTION
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "products": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": Products::MAX_PRODUCTS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {
                                "type": "string",
                                "maxLength": Products::MAX_NAME_CHARS,
                                "description": "Its name, as its page \
                                                gives it.",
                            },
                            "link": {
                                "type": "string",
                                "format": "uri",
                                "description": "Its own http or https page, \
                                                which its card opens.",
                            },
                            "price": {
                                "type": "string",
                                "maxLength": Products::MAX_PRICE_CHARS,
                                "description": "Its price as its page shows \
                                                it, with the currency.",
                            },
                            "shop": {
                                "type": "string",
                                "maxLength": Products::MAX_SHOP_CHARS,
                                "description": "The shop that sells it.",
                            },
                            "note": {
                                "type": "string",
                                "maxLength": Products::MAX_NOTE_CHARS,
                                "description": "The one fact that sets it \
                                                apart from the others.",
                            },
                            "picture": {
                                "type": "string",
                                "format": "uri",
                                "description": "Its picture's http or https \
                                                address, from its page \
                                                (read_page's `picture`).",
                            },
                        },
                        "required": ["name", "link"],
                    },
                },
            },
            "required": ["products"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Show the user products as cards")
    }

    fn guidelines(&self) -> &[&str] {
        Self::GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn needs_computer(&self) -> bool {
        self.keeper.on_computer()
    }

    fn runs_programs(&self) -> bool {
        self.keeper.on_computer()
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let products = Products::from_value(input.clone()).map_err(|why| {
            ToolError::Failed(args::refusal(self, &input, why))
        })?;
        let (chat, message) = (cx.chat(), cx.message());
        self.check_once(chat, message, &products)?;
        let pictures = products.0.iter().map(|p| p.picture.as_deref());
        let shown = show_pictures(&self.keeper, cx, pictures).await?;
        self.shown_once(chat, message, &products);
        Ok(serde_json::to_string(&shown).expect("Serializes"))
    }
}

#[async_trait]
impl Tool for ShowPlaces {
    fn name(&self) -> &str {
        Places::TOOL
    }

    fn description(&self) -> &str {
        Self::DESCRIPTION
    }

    fn schema(&self) -> Value {
        let label = |max: usize, description: &str| {
            json!({
                "type": "string",
                "maxLength": max,
                "description": description,
            })
        };
        let address = |description: &str| {
            json!({
                "type": "string",
                "format": "uri",
                "description": description,
            })
        };
        json!({
            "type": "object",
            "properties": {
                "places": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": Places::MAX_PLACES,
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": label(
                                Places::MAX_NAME_CHARS,
                                "Its name, as its page gives it.",
                            ),
                            "kind": label(
                                Places::MAX_KIND_CHARS,
                                "What kind of place it is, in a few words, \
                                 as \"Tennis courts\".",
                            ),
                            "address": label(
                                Places::MAX_ADDRESS_CHARS,
                                "Its street address, as its page gives it.",
                            ),
                            "rating": {
                                "type": "object",
                                "properties": {
                                    "score": {
                                        "type": "number",
                                        "minimum": 0,
                                        "maximum": Places::MAX_SCORE,
                                        "description": "Out of 5, to one \
                                                        decimal.",
                                    },
                                    "by": label(
                                        Places::MAX_BY_CHARS,
                                        "Whose rating it is: the site or \
                                         guide that gave it.",
                                    ),
                                    "count": {
                                        "type": "integer",
                                        "minimum": 0,
                                        "maximum": u32::MAX,
                                        "description": "Number of ratings.",
                                    },
                                },
                                "required": ["score", "by"],
                                "description": "Its rating, as a page \
                                                shows it.",
                            },
                            "hours": label(
                                Places::MAX_HOURS_CHARS,
                                "Its hours, as its page says them.",
                            ),
                            "note": label(
                                Places::MAX_NOTE_CHARS,
                                "Why it fits what the user asked.",
                            ),
                            "link": address(
                                "The http or https page its values came \
                                 from, which its card opens.",
                            ),
                            "picture": address(
                                "Its picture's http or https address, from \
                                 its page (read_page's `picture`).",
                            ),
                        },
                        "required": ["name"],
                    },
                },
            },
            "required": ["places"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Show the user places as cards")
    }

    fn guidelines(&self) -> &[&str] {
        Self::GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn needs_computer(&self) -> bool {
        self.keeper.on_computer()
    }

    fn runs_programs(&self) -> bool {
        self.keeper.on_computer()
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let places = Places::from_value(input.clone()).map_err(|why| {
            ToolError::Failed(args::refusal(self, &input, why))
        })?;
        let pictures = places.0.iter().map(|p| p.picture.as_deref());
        let shown = show_pictures(&self.keeper, cx, pictures).await?;
        Ok(serde_json::to_string(&shown).expect("Serializes"))
    }
}

#[async_trait]
impl Tool for ShowOrder {
    fn name(&self) -> &str {
        Order::TOOL
    }

    fn description(&self) -> &str {
        Self::DESCRIPTION
    }

    fn schema(&self) -> Value {
        let label = |max: usize, description: &str| {
            json!({
                "type": "string",
                "maxLength": max,
                "description": description,
            })
        };
        let (id, when) = (Order::MAX_ID_CHARS, Order::MAX_WHEN_CHARS);
        json!({
            "type": "object",
            "properties": {
                "shop": label(Products::MAX_SHOP_CHARS, "The shop."),
                "stage": {
                    "type": "string",
                    "enum": [
                        "ordered",
                        "shipped",
                        "out_for_delivery",
                        "delivered",
                        "delayed",
                        "cancelled",
                    ],
                    "description": "Where it stands, by the latest page or \
                                    mail.",
                },
                "items": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": Order::MAX_ITEMS,
                    "items": label(Order::MAX_ITEM_CHARS, "An item."),
                    "description": "What was ordered, as the shop names it.",
                },
                "number": label(id, "The order's number at the shop."),
                "total": label(
                    Products::MAX_PRICE_CHARS,
                    "Its total as the shop shows it, with the currency.",
                ),
                "placed": label(when, "When it was placed, as worded."),
                "carrier": label(id, "Who delivers it."),
                "tracking": label(id, "The carrier's tracking number."),
                "arrives": label(when, "When it arrives, as worded."),
                "link": {
                    "type": "string",
                    "format": "uri",
                    "description": "The order's http or https page, or its \
                                    tracking page.",
                },
            },
            "required": ["shop", "stage"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Show the user an order as a card")
    }

    fn guidelines(&self) -> &[&str] {
        Self::GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        input: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        Order::from_value(input.clone()).map_err(|why| {
            ToolError::Failed(args::refusal(self, &input, why))
        })?;
        Ok(Self::SHOWN.to_owned())
    }
}
