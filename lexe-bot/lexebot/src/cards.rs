//! Cards the agent shows the user: products, by `show_products`, each with
//! its picture, which a [`Keeper`] keeps as it keeps `show_pictures`' own;
//! and an order, by `show_order`, as it stood when the call was made. The
//! core cleans each input ([`Products`], [`Order`]), and a client reads a
//! call as the tool does.

use std::sync::Arc;

use async_trait::async_trait;
use lexe_bot_agent::{
    computer::{Computer, ComputerError},
    tools::{Tool, ToolContext, ToolError},
};
use lexe_bot_core::{
    log::{BlobRef, Gate, Mode},
    order::Order,
    pictures::{NotShown, Shown},
    products::Products,
};
use serde_json::{Value, json};

use crate::pictures::{Keeper, Unshown};

#[cfg(test)]
mod test;

/// `show_products`, which keeps its pictures with `keeper`, and
/// `show_order`.
pub fn tools(keeper: Arc<Keeper>) -> [Arc<dyn Tool>; 2] {
    [Arc::new(ShowProducts { keeper }), Arc::new(ShowOrder)]
}

/// Shows the user products, each a card with its picture.
pub(crate) struct ShowProducts {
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
         once, in one show_products call. The user can't answer on a card; \
         to ask, use ask_user.",
    ];

    /// Shows `pictures`, each a product's place and its picture's address,
    /// as [`Keeper::show_all`] does on `computer` once it is ready. An
    /// unavailable computer would fail the turn, so instead it shows none,
    /// and each product shows without its picture.
    async fn show<'a>(
        &self,
        computer: impl Future<Output = Result<&'a dyn Computer, ToolError>>,
        pictures: &[(usize, &str)],
    ) -> Result<(Shown, Vec<BlobRef>), ToolError> {
        let shown = async {
            let computer = computer.await?;
            self.keeper
                .show_all(computer, pictures.iter().copied())
                .await
        };
        match shown.await {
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
                Ok((shown, Vec::new()))
            }
            shown => shown,
        }
    }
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

    fn runs_programs(&self) -> bool {
        true
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let products =
            Products::from_value(input).map_err(ToolError::Failed)?;
        let pictures = products.0.iter().zip(1..).filter_map(|(p, n)| {
            let url = p.picture.as_deref()?;
            Some((n, url))
        });
        let pictures = pictures.collect::<Vec<_>>();

        // Products without pictures fetch nothing, so need no computer.
        let (shown, blobs) = match pictures.is_empty() {
            true => (Shown::default(), Vec::new()),
            false => self.show(cx.computer(), &pictures).await?,
        };
        for blob in blobs {
            cx.give(blob);
        }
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
        Order::from_value(input).map_err(ToolError::Failed)?;
        Ok(Self::SHOWN.to_owned())
    }
}
