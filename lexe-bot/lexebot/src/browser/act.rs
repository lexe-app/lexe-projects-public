//! The browser tools that act on the page in the chat's tab, as a person's
//! hand would ([`driver::act`]): each names what it acts on by a reference
//! from `browser_read`, and by the model's words, `element`, which the
//! call's card shows. Each but `browser_back` asks for approval as `shell`
//! does. `browser_type` also types a secret of the user's by its name into
//! a field at the site the call names, which the card shows; such a call
//! asks as `secret_request` does. A press, a click, a key or Enter after
//! typing, says whether it pays: one that charges the user or commits them
//! to pay asks in every mode for a signed approval, on a card that names
//! what it presses as the page names it, the page's host and what the press
//! settles. It runs only as approved: while the tab is on that host and the
//! page names what it presses as it did, and within [`BrowserAct::MAX_AGE`]
//! of the asking. Once pressed, it is recorded as an effect. A press that
//! says it doesn't pay is refused where the page names what it presses as
//! one that does.
//!
//! [`driver::act`]: lexe_cloud_browser::driver::act

use lexe_bot_agent::{
    computer::Computer,
    tools::{Bound, args, shell::ShellTool},
};
use lexe_bot_core::{
    log::{GateReason, SecretUse},
    text,
};
use lexe_cloud_browser::driver::act::{
    Act, Admit, Guarded, Key, Pressed, Typed,
};
use serde::Serialize;

use super::*;
use crate::{time, user_secrets};

#[cfg(test)]
mod test;

/// A browser tool that acts on the page.
pub(super) struct BrowserAct {
    driven: Driven,
    kind: Kind,
    /// The user's secrets, which `browser_type` types by name, and where
    /// their sites are.
    secrets: Arc<dyn SecretSource>,
    reach: Reach,
}

#[derive(Copy, Clone, Debug)]
enum Kind {
    Click,
    Type,
    Choose,
    Key,
    Back,
    Upload,
}

/// Where a secret of the user's is typed: only into a field of a page at
/// the call's site, one of its sites ([`Guarded`]).
struct SecretSites {
    name: String,
    sites: Vec<String>,
    /// The host the call names, which its card shows.
    site: String,
    /// Where its sites' pages are.
    reach: Reach,
}

/// A press that pays, for its card: what it presses in the model's words,
/// and what it settles.
struct Press {
    /// As a card shows them: the key's name, or the quoted `element`, after
    /// "Enter in" for Enter after typing.
    pressed: String,
    /// The `element`, whole; empty for a key.
    element: String,
    settles: String,
}

/// What a press that pays was asked on, which its approval binds: the
/// page's host, when, and what the page said it presses then
/// ([`Driver::pressed`]).
#[derive(Serialize, Deserialize)]
struct Card {
    host: String,
    /// In milliseconds since the Unix epoch.
    asked: u64,
    /// Required even where it is `None`, so that a card bound without it
    /// is no approval.
    #[serde(deserialize_with = "Option::deserialize")]
    pressed: Option<Pressed>,
}

#[derive(Deserialize)]
struct ThingInput {
    #[serde(rename = "ref")]
    reference: String,
}

#[derive(Deserialize)]
struct TypeInput {
    #[serde(rename = "ref")]
    reference: String,
    text: Option<String>,
    /// A secret's name, typed in place of `text`.
    secret: Option<String>,
    /// The host of the field's page: needed with `secret`, ignored with
    /// `text`.
    site: Option<String>,
    #[serde(default)]
    enter: bool,
}

#[derive(Deserialize)]
struct ChooseInput {
    #[serde(rename = "ref")]
    reference: String,
    option: String,
}

#[derive(Deserialize)]
struct KeyInput {
    key: String,
}

#[derive(Deserialize)]
struct UploadInput {
    #[serde(rename = "ref")]
    reference: String,
    path: String,
}

/// What a press says of itself.
#[derive(Deserialize)]
struct PressInput {
    pays: Option<bool>,
    settles: Option<String>,
    element: Option<String>,
    key: Option<String>,
    /// The name of the secret `browser_type` types before its Enter.
    secret: Option<String>,
}

impl BrowserAct {
    /// The most characters of what a press that pays settles.
    const MAX_SETTLES_CHARS: usize = 300;
    /// The most characters of a paying press's element on its card.
    const MAX_ELEMENT_CHARS: usize = 200;
    /// The double quotes, straight, curly and others, which a paying press's
    /// card shows as single ones in its element.
    const DOUBLE_QUOTES: [char; 9] =
        ['"', '“', '”', '„', '‟', '″', '＂', '«', '»'];
    /// What buttons that pay say, matched anywhere in a name as
    /// [`Self::names_paying`] reads it. They are a floor under the model's
    /// own `pays`: a press it says doesn't pay is refused when its
    /// `element` names one that does, or the page's name of what it presses
    /// does ([`Self::check`]), and so is an upload, as the driver clicks
    /// what isn't a file field. So a paying button passes it only where the
    /// page and the model both name it otherwise. No name of a reservation
    /// or a booking is here, as a free booking must pass with
    /// `pays: false`, and a name the floor caught would leave the model no
    /// honest way to say so.
    const PAYING: &[&str] = &[
        // Orders and purchases
        "place order",
        "place your order",
        "submit order",
        "confirm order",
        "complete order",
        "complete purchase",
        "confirm purchase",
        "buy now",
        "place bid",
        // Payments, and bookings that name theirs
        "pay now",
        "confirm and pay",
        "complete payment",
        "confirm payment",
        "submit payment",
        "send money",
        "book and pay",
        "pay and book",
    ];
    /// The description of a press's `pays`.
    const PAYS: &str = "True if this press itself charges the user or \
                        commits them to pay: it places a paid order, buys a \
                        ticket, starts a subscription, pays a deposit, or \
                        books with their card held or a fee for cancelling. \
                        False for every other press, a free booking and a \
                        step on the way to paying, such as Add to cart, \
                        Proceed to checkout or Continue, included. Where the \
                        page doesn't show whether the press charges, true.";
    /// The description of a press's `settles`.
    const SETTLES: &str = "With pays: what the press settles, shown to the \
                           user when they are asked: what they get, the \
                           total, what pays and the terms. For example \
                           'Anker USB-C cable, $13.01 total ($11.99 + $1.02 \
                           tax), free delivery Tue, Visa ending 4242'.";
    /// What a press that pays and doesn't say what it settles is told.
    const NO_SETTLES: &str = "With pays true, give settles: what the user \
                              gets, the total, what pays and the terms.";
    /// The refusal of a press that pays and doesn't name what it presses.
    const NO_ELEMENT: &str = "Give element: what you press in your words, \
                              which the user's card shows.";
    /// The refusal of a press that says it doesn't pay and names one that
    /// does ([`Self::PAYING`]).
    const LOOKS_PAYING: &str = "This looks like a press that pays. Call it \
                                again with pays true and what it settles.";
    /// The refusal of an upload whose `element` names a press that pays
    /// ([`Self::PAYING`]).
    const UPLOAD_PAYS: &str = "This names a press that pays, and an upload \
                               goes into a file field or the file chooser a \
                               button opens. Give the reference of that field \
                               or button, and its name.";
    /// The refusal of a press that pays as Enter after a secret, whose card
    /// would say nothing of the secret.
    const SECRET_PAYS: &str = "Type the secret without enter first, then make \
                               the press that pays as a call of its own.";
    /// The refusal of a press that pays whose tab left the host its card
    /// named.
    const MOVED: &str = "The page has moved to another site since this was \
                         approved. Read it again.";
    /// The refusal of a press that pays whose chat's tab is gone.
    const GONE: &str = "The page this was asked on is gone. Read the page \
                        again and ask again.";
    /// The refusal of a press that pays whose page names what it presses
    /// otherwise than when its card was asked.
    const PAGE_CHANGED: &str = "The page changed what this presses. Read it \
                                again and ask again.";
    /// Why a press that pays isn't asked: its tab's address couldn't be
    /// read, so its card would name no host.
    const NO_HOST: &str = "Couldn't read the page's address. Read the page \
                           again.";
    /// The refusal of a press that pays run with no card's approval.
    const UNAPPROVED: &str = "A press that pays runs only once the user \
                              approved its card. Call it again to ask them.";
    /// How long after its asking a press that pays may still run. A price
    /// or a cart can change while its card waits, and the card's words are
    /// from when it was asked.
    pub(super) const MAX_AGE: Duration = Duration::from_secs(15 * 60);

    /// Each act's tool, with the user's `secrets`, whose sites are where
    /// `reach` says.
    pub(super) fn all(
        driven: &Driven,
        secrets: &Arc<dyn SecretSource>,
        reach: &Reach,
    ) -> Vec<Self> {
        let kinds = [
            Kind::Click,
            Kind::Type,
            Kind::Choose,
            Kind::Key,
            Kind::Back,
            Kind::Upload,
        ];
        let tool = |kind| Self {
            driven: driven.clone(),
            kind,
            secrets: secrets.clone(),
            reach: reach.clone(),
        };
        kinds.into_iter().map(tool).collect()
    }

    async fn act(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let press = self.press(&input).map_err(ToolError::Failed)?;
        let (act, secret) =
            self.input(&input).await.map_err(ToolError::Failed)?;
        let chat = helpers::session(cx.chat())?;
        let bound = cx.bound().cloned();
        let computer = cx.computer().await?;
        let paid = match press {
            Some(press) => {
                let approved = self.approved(bound.as_ref(), computer, chat);
                Some((press, approved.await?))
            }
            None => None,
        };

        let card = paid.as_ref().map(|(_, card)| card);
        let check = |now: Option<&Pressed>| self.check(card, now);
        let computer = &self.driven.machine(computer).await?;
        let mut say = |text: &str| cx.output(text);
        let outcome = self
            .driven
            .driver()
            .act_checked(computer, chat, act, &check, &mut say);
        let outcome = outcome.await.map_err(helpers::tool_error)?;
        // All we know is that it was pressed on that host, as its card named
        // it, and what the model said it settles.
        if let Some((press, card)) = paid {
            let (pressed, _) = self.named(&press, card.pressed.as_ref());
            let place = Self::place(&card.host, card.pressed.as_ref());
            let what = format!("Pressed {pressed} on {place}");
            let detail = json!({
                "host": card.host,
                "pressed": pressed,
                "said_to_settle": press.settles,
            });
            cx.effect(what, detail);
        }
        let mut answer = helpers::outcome(&outcome)?;
        if let Some(name) = secret {
            let typed = format!("The secret {name}, which you don't see.");
            answer["typed"] = json!(typed);
        }
        Ok(answer.to_string())
    }

    /// The act a call with `input` asks for, and the name of the secret it
    /// types, if it types one.
    async fn input(
        &self,
        input: &Value,
    ) -> Result<(Act, Option<String>), String> {
        // As `e3`, which models may send as browser_read shows it, `[e3]`.
        let reference = |reference: String| {
            let reference = reference.trim();
            let reference = reference.trim_start_matches('[');
            reference.trim_end_matches(']').to_owned()
        };
        let mut secret = None;
        let act = match self.kind {
            Kind::Click => {
                let input = args::read::<ThingInput>(self, input)?;
                Act::Click {
                    reference: reference(input.reference),
                }
            }
            Kind::Type => {
                let input = args::read::<TypeInput>(self, input)?;
                let both = "Give either text or a secret, not both.";
                let neither = "Give the text to type, or a secret's name.";
                let no_site = "Give site, the host of the field's page, \
                               with a secret.";
                let text = match (input.text, input.secret) {
                    (Some(text), None) => Typed::Text(text),
                    (None, Some(name)) => {
                        let site = input.site.ok_or(no_site)?;
                        let (name, guarded) = self.secret(&name, site).await?;
                        secret = Some(name);
                        Typed::Guarded(guarded)
                    }
                    (Some(_), Some(_)) => return Err(both.to_owned()),
                    (None, None) => return Err(neither.to_owned()),
                };
                Act::Type {
                    reference: reference(input.reference),
                    text,
                    enter: input.enter,
                }
            }
            Kind::Choose => {
                let input = args::read::<ChooseInput>(self, input)?;
                Act::Choose {
                    reference: reference(input.reference),
                    option: input.option,
                }
            }
            Kind::Key => {
                let input = args::read::<KeyInput>(self, input)?;
                Act::Press(Self::key(&input.key)?)
            }
            Kind::Back => Act::Back,
            Kind::Upload => {
                let input = args::read::<UploadInput>(self, input)?;
                Act::Upload {
                    reference: reference(input.reference),
                    path: self.driven.resolve(input.path),
                }
            }
        };
        Ok((act, secret))
    }

    /// The press that pays a call with `input` makes, if it makes one; or
    /// why it is refused: a press that doesn't say whether it pays, one that
    /// pays and doesn't say what it settles or what it presses, one that
    /// pays as Enter after a secret, or one that says it doesn't pay and
    /// names one that does ([`Self::PAYING`]). An upload that names one is
    /// refused too.
    fn press(&self, input: &Value) -> Result<Option<Press>, String> {
        if let Kind::Upload = self.kind {
            let element = input["element"].as_str().unwrap_or_default();
            return match Self::names_paying(element) {
                true => Err(Self::UPLOAD_PAYS.to_owned()),
                false => Ok(None),
            };
        }
        if !self.presses(input) {
            return Ok(None);
        }
        let input = args::read::<PressInput>(self, input)?;
        let element = input.element.as_deref().unwrap_or_default();
        match input.pays {
            None => Err(Self::no_pays()),
            Some(false) => match Self::names_paying(element) {
                true => Err(Self::LOOKS_PAYING.to_owned()),
                false => Ok(None),
            },
            Some(true) if input.secret.is_some() =>
                Err(Self::SECRET_PAYS.to_owned()),
            Some(true) => {
                let settles = input.settles.unwrap_or_default();
                let (what, max) = ("What it settles", Self::MAX_SETTLES_CHARS);
                let settles = text::checked_label(&settles, what, max)
                    .map_err(|why| {
                        let more = Self::NO_SETTLES;
                        format!("{why} {more}")
                    })?;
                let quoted = || Self::quoted(element).ok_or(Self::NO_ELEMENT);
                let (pressed, element) = match self.kind {
                    Kind::Key => {
                        let key = input.key.as_deref().unwrap_or_default();
                        (Self::key(key)?.name.to_owned(), "")
                    }
                    Kind::Type => {
                        let quoted = quoted()?;
                        (format!("Enter in {quoted}"), element)
                    }
                    _ => (quoted()?, element),
                };
                Ok(Some(Press {
                    pressed,
                    element: element.to_owned(),
                    settles,
                }))
            }
        }
    }

    /// `name` as a card shows it: as a [`text::cut_label`] of at most
    /// [`Self::MAX_ELEMENT_CHARS`], in quotes no double quote of its can
    /// close, so that the host stands after it. `None` if nothing is left.
    fn quoted(name: &str) -> Option<String> {
        let name = text::cut_label(name, Self::MAX_ELEMENT_CHARS)?;
        let single = name.replace(Self::DOUBLE_QUOTES, "'");
        Some(format!("“{single}”"))
    }

    /// What `press` presses, as its card's first line names it, and the
    /// line after, if any, by `page`, the page's name of what it presses:
    /// the page's name where it has one, then the model's words if they
    /// differ ([`Self::floor_words`]); for Enter after typing, the model's
    /// words, then the page's name of the button Enter presses.
    fn named(
        &self,
        press: &Press,
        page: Option<&Pressed>,
    ) -> (String, Option<String>) {
        let page =
            page.and_then(|page| Some((page, Self::quoted(&page.name)?)));
        let Some((page, quoted)) = page else {
            return (press.pressed.clone(), None);
        };
        match self.kind {
            Kind::Type => {
                let presses = format!("That presses {quoted}");
                (press.pressed.clone(), Some(presses))
            }
            Kind::Key => (quoted, None),
            _ => {
                let same = Self::floor_words(&page.name)
                    == Self::floor_words(&press.element);
                let described = format!("Described as {}", press.pressed);
                (quoted, (!same).then_some(described))
            }
        }
    }

    /// Where a card names a press on the page at `host`, by `page`, the
    /// page's name of what it presses: there, or in a frame of another
    /// host on it.
    fn place(host: &str, page: Option<&Pressed>) -> String {
        match page.and_then(|page| page.frame_host.as_deref()) {
            Some(frame) => format!("{host}, in a frame from {frame}"),
            None => host.to_owned(),
        }
    }

    /// Refuses what a press presses as the page names it now, `now`, once
    /// the driver has found it: for a press that pays, anything but what
    /// its `card` was asked on; for any other, a name of the floor
    /// ([`Self::PAYING`]).
    fn check(
        &self,
        card: Option<&Card>,
        now: Option<&Pressed>,
    ) -> Result<(), String> {
        if let Some(card) = card {
            return match now == card.pressed.as_ref() {
                true => Ok(()),
                false => Err(Self::PAGE_CHANGED.to_owned()),
            };
        }
        let paying = now.is_some_and(|now| Self::names_paying(&now.name));
        match (paying, self.kind) {
            (false, _) => Ok(()),
            (true, Kind::Upload) => Err(Self::UPLOAD_PAYS.to_owned()),
            (true, _) => Err(Self::no_pays()),
        }
    }

    /// The refusal of a press that doesn't say whether it pays. It carries
    /// the whole rule: a chat begun before `pays` keeps the tool
    /// declarations it began with, so its model learns of `pays` here alone.
    fn no_pays() -> String {
        let (pays, settles) = (Self::PAYS, Self::NO_SETTLES);
        format!("Call it again with pays. pays: {pays} {settles}")
    }

    /// Whether `name` names a press that pays ([`Self::PAYING`]), as
    /// [`Self::floor_words`] reads it.
    fn names_paying(name: &str) -> bool {
        let words = Self::floor_words(name);
        Self::PAYING.iter().any(|paying| words.contains(paying))
    }

    /// `name` as the floor reads it: in lower case, with "&" as "and" and
    /// each run of white space, a no-break space's too, as one space. Only
    /// its letters, digits, white space and ASCII's printing characters are
    /// read, so that no unseen character splits a name.
    fn floor_words(name: &str) -> String {
        let seen = |c: &char| {
            c.is_alphanumeric() || c.is_whitespace() || c.is_ascii_graphic()
        };
        let name = name.chars().filter(seen).collect::<String>();
        let name = name.to_lowercase().replace('&', " and ");
        name.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The card a press that pays runs on as approved, or why it may not
    /// run: it runs with `bound` holding its [`Card`], within
    /// [`Self::MAX_AGE`] of its asking, and with `session`'s tab still on
    /// the card's host.
    async fn approved(
        &self,
        bound: Option<&Value>,
        computer: &dyn Computer,
        session: Option<Session>,
    ) -> Result<Card, ToolError> {
        let failed = |why: &str| ToolError::Failed(why.to_owned());
        let card = bound.and_then(|bound| Card::deserialize(bound).ok());
        let card = card.ok_or_else(|| failed(Self::UNAPPROVED))?;
        let max_age = Self::MAX_AGE;
        let age = time::now_ms().saturating_sub(card.asked);
        if age > max_age.as_millis() as u64 {
            let minutes = max_age.as_secs() / 60;
            return Err(ToolError::Failed(format!(
                "This was asked more than {minutes} minutes ago, and the page \
                 may have changed. Read it again and ask again."
            )));
        }
        let tab = self.tab(computer, session).await?;
        let tab = tab.ok_or_else(|| failed(Self::GONE))?;
        match Self::host(&tab).is_some_and(|host| host == card.host) {
            true => Ok(card),
            false => Err(failed(Self::MOVED)),
        }
    }

    /// Whether a call with `input` presses: a click, a key, or Enter after
    /// typing.
    fn presses(&self, input: &Value) -> bool {
        match self.kind {
            Kind::Click | Kind::Key => true,
            Kind::Type => input["enter"] == true,
            Kind::Choose | Kind::Back | Kind::Upload => false,
        }
    }

    /// Whether a call with `input` is a press that pays ([`Self::press`]).
    fn pays(&self, input: &Value) -> bool {
        self.presses(input) && input["pays"] == true
    }

    /// The key named `name`, or why `browser_key` doesn't press it.
    fn key(name: &str) -> Result<Key, String> {
        Key::named(name).ok_or_else(|| {
            let names = Key::ALL.map(|key| key.name).join(", ");
            format!("browser_key presses only these keys: {names}")
        })
    }

    /// `session`'s tab, if it has one.
    async fn tab(
        &self,
        computer: &dyn Computer,
        session: Option<Session>,
    ) -> Result<Option<Listed>, ToolError> {
        let computer = &self.driven.machine(computer).await?;
        let driver = self.driven.driver();
        let tabs = driver.tabs(computer, session, &mut |_| ()).await;
        let tabs = tabs.map_err(helpers::tool_error)?;
        Ok(tabs.into_iter().find(|tab| tab.in_use == Some(InUse::Here)))
    }

    /// The host of `tab`'s page, if its address can be read.
    fn host(tab: &Listed) -> Option<String> {
        let url = Url::parse(&tab.url).ok()?;
        url.host_str().map(str::to_owned)
    }

    /// The secret named `name`, to type into a field of a page at `site`:
    /// its name as kept, and its value, guarded.
    async fn secret(
        &self,
        name: &str,
        site: String,
    ) -> Result<(String, Guarded), String> {
        let kept = self.secrets.secret(name).await?;
        user_secrets::check_use(&kept.secret, SecretUse::Page)?;
        let sites = SecretSites {
            name: kept.secret.name.clone(),
            sites: kept.secret.sites,
            site,
            reach: self.reach.clone(),
        };
        let value = kept.value.expose().to_owned();
        Ok((kept.secret.name, Guarded::new(value, sites)))
    }

    /// The schema of an act on a thing: its `ref` and `element`, then the
    /// properties `more`, required unless they have a default.
    fn thing(more: Value) -> Value {
        let mut properties = json!({
            "ref": {
                "type": "string",
                "description": "The thing's reference from browser_read, \
                                as e3.",
            },
            "element": {
                "type": "string",
                "description": "The thing in your words, as the user would \
                                name it, such as: the \"Add to cart\" \
                                button. The user sees it.",
            },
        });
        let mut required = vec![json!("ref"), json!("element")];
        for (name, property) in more.as_object().into_iter().flatten() {
            properties[name] = property.clone();
            if property.get("default").is_none() {
                required.push(json!(name));
            }
        }
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
        })
    }

    /// Adds to `schema` a press's properties, `pays` and `settles`, with
    /// `when` before `pays`'s description.
    fn add_press(schema: &mut Value, when: &str) {
        let what = Self::PAYS;
        let properties = &mut schema["properties"];
        properties["pays"] = json!({
            "type": "boolean",
            "description": format!("{when}{what}"),
        });
        properties["settles"] = json!({
            "type": "string",
            "description": Self::SETTLES,
        });
    }
}

#[async_trait]
impl Tool for BrowserAct {
    fn name(&self) -> &str {
        match self.kind {
            Kind::Click => "browser_click",
            Kind::Type => "browser_type",
            Kind::Choose => "browser_choose",
            Kind::Key => "browser_key",
            Kind::Back => "browser_back",
            Kind::Upload => "browser_upload",
        }
    }

    fn description(&self) -> &str {
        match self.kind {
            Kind::Click =>
                "Click a thing on the page in your browser, as a person's \
                 mouse does. Answers what it clicked, then the page it led \
                 to, or else the page's lines that changed, each after its \
                 number, and any dialog the page opened or file it \
                 downloaded. A dialog is answered as it opens: a confirm \
                 accepted, a prompt dismissed.",
            Kind::Type =>
                "Type text into a field on the page in your browser, as a \
                 person's keyboard does, in place of what the field holds; \
                 enter presses Enter after it. Give text, or a secret of the \
                 user's by its name with the field's site. Answers as \
                 browser_click does.",
            Kind::Choose =>
                "Choose an option of a list on the page in your browser, a \
                 select, by the option's name as browser_read shows it. \
                 Choose from a list the page draws itself with \
                 browser_click. Answers as browser_click does.",
            Kind::Key =>
                "Press a key in your browser, on what has the focus: Enter, \
                 Escape, Tab, Shift+Tab, ArrowUp, ArrowDown, ArrowLeft, \
                 ArrowRight, PageUp, PageDown, Home, End, Backspace, Delete \
                 or Space. Answers as browser_click does.",
            Kind::Back =>
                "Go back to the page before in your browser's tab, as its \
                 back button does. Answers as browser_click does.",
            Kind::Upload =>
                "Put a file of your computer into a file field on the page \
                 in your browser, or into the file chooser a button opens. \
                 Answers as browser_click does.",
        }
    }

    fn schema(&self) -> Value {
        match self.kind {
            Kind::Click => {
                let mut schema = Self::thing(json!({}));
                Self::add_press(&mut schema, "");
                // `settles` goes with `pays: true`.
                schema["required"] = json!(["ref", "element", "pays"]);
                schema
            }
            Kind::Type => {
                let mut schema = Self::thing(json!({
                    "text": {
                        "type": "string",
                        "description": "What the field is to hold.",
                    },
                    "secret": {
                        "type": "string",
                        "description": "The name of one of the user's \
                                        secrets to type in place of text. \
                                        lexe.bot types it for you, only on \
                                        a page of one of the secret's \
                                        sites; you never see it.",
                    },
                    "site": {
                        "type": "string",
                        "description": "With secret, and needed with \
                                        it: the host of the page the \
                                        field is on, as \
                                        accounts.example.com. The user \
                                        sees it, and the call is refused \
                                        if the browser is elsewhere.",
                    },
                    "enter": {
                        "type": "boolean",
                        "default": false,
                        "description": "Press Enter after it, as to \
                                        search. With enter, pays is \
                                        required.",
                    },
                }));
                Self::add_press(&mut schema, "Read only with enter. ");
                // Exactly one of `text` and `secret`, so neither is
                // required, nor `site`, which goes with `secret`, nor a
                // press's, read only with `enter`.
                schema["required"] = json!(["ref", "element"]);
                schema
            }
            Kind::Choose => Self::thing(json!({
                "option": {
                    "type": "string",
                    "description": "The option's name, as browser_read \
                                    shows it.",
                },
            })),
            Kind::Key => {
                let mut schema = json!({
                    "type": "object",
                    "properties": {
                        "key": {
                            "type": "string",
                            "enum": Key::ALL.map(|key| key.name),
                        },
                    },
                    "required": ["key", "pays"],
                });
                Self::add_press(&mut schema, "");
                schema
            }
            Kind::Back => json!({ "type": "object", "properties": {} }),
            Kind::Upload => Self::thing(json!({
                "path": {
                    "type": "string",
                    "description": "The file's path on your computer.",
                },
            })),
        }
    }

    fn snippet(&self) -> Option<&str> {
        Some(match self.kind {
            Kind::Click => "Click a thing on the page in your browser",
            Kind::Type => "Type into a field on the page in your browser",
            Kind::Choose => "Choose an option of a list in your browser",
            Kind::Key => "Press a key in your browser",
            Kind::Back => "Go back a page in your browser",
            Kind::Upload => "Put a file into a field in your browser",
        })
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, mode: Mode, input: &Value) -> Option<Gate> {
        if self.pays(input) {
            return Some(Gate::SignedApproval);
        }
        match self.kind {
            Kind::Back => None,
            // As `secret_request`'s.
            Kind::Type if input.get("secret").is_some() =>
                ShellTool.gate(mode, input),
            Kind::Click
            | Kind::Type
            | Kind::Choose
            | Kind::Key
            | Kind::Upload => helpers::changes(mode),
        }
    }

    fn gate_reason(&self, _: Mode, input: &Value) -> Option<GateReason> {
        self.pays(input).then_some(GateReason::Pays)
    }

    fn runs_programs(&self) -> bool {
        true
    }

    async fn bind(
        &self,
        input: &Value,
        computer: &dyn Computer,
        chat: Option<NodeId>,
        _: Option<&str>,
    ) -> Result<Bound, ToolError> {
        let press = self.press(input).map_err(ToolError::Failed)?;
        let Some(press) = press else {
            return Ok(Bound::default());
        };
        let session = helpers::session(chat)?;
        let tab = self.tab(computer, session).await.ok().flatten();
        let host = tab.as_ref().and_then(Self::host);
        let no_host = || ToolError::Failed(Self::NO_HOST.to_owned());
        let host = host.ok_or_else(no_host)?;

        // What the page says it presses, which the card names, and the
        // press must press as approved. A press that pays types no secret
        // (`Self::press`), so this reads none.
        let (act, _) = self.input(input).await.map_err(ToolError::Failed)?;
        let machine = &self.driven.machine(computer).await?;
        let pressed = self
            .driven
            .driver()
            .pressed(machine, session, &act, &mut |_| ())
            .await
            .map_err(helpers::tool_error)?;
        let (named, more) = self.named(&press, pressed.as_ref());
        let place = Self::place(&host, pressed.as_ref());
        let preview = text::press_preview(
            &named,
            &place,
            more.as_deref(),
            &press.settles,
        );
        let card = Card {
            host,
            asked: time::now_ms(),
            pressed,
        };
        Ok(Bound {
            value: json!(card),
            preview: Some(preview),
        })
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.act(input, cx).await
    }
}

impl Admit for SecretSites {
    fn page(&self, url: &str) -> Result<(), String> {
        match self.admits(url) {
            true => Ok(()),
            false => Err(self.elsewhere("This page is elsewhere.")),
        }
    }

    fn field(&self, url: &str) -> Result<(), String> {
        if !self.at_site(url) {
            return Err(self.off_site());
        }
        match self.admits(url) {
            true => Ok(()),
            false =>
                Err(self.elsewhere("This field is in a frame from elsewhere.")),
        }
    }
}

impl SecretSites {
    /// Whether a page at `url` is on one of its sites: `https` on the
    /// default port, its host one of them. A test's own server serves them
    /// over plain HTTP on its port instead.
    fn admits(&self, url: &str) -> bool {
        let Ok(url) = Url::parse(url) else {
            return false;
        };
        match self.reach {
            Reach::Public => user_secrets::on_sites(&url, &self.sites),
            #[cfg(any(test, feature = "test-utils"))]
            Reach::Local(addr) => {
                let host = url.host_str().unwrap_or_default();
                url.scheme() == "http"
                    && url.port() == Some(addr.port())
                    && self.sites.iter().any(|site| site == host)
            }
        }
    }

    /// Whether a page at `url` has the call's site as its host.
    fn at_site(&self, url: &str) -> bool {
        let url = Url::parse(url);
        url.is_ok_and(|url| url.host_str() == Some(self.site.as_str()))
    }

    /// The refusal of a field whose page isn't at the call's site.
    fn off_site(&self) -> String {
        let site = &self.site;
        format!("The field isn't on a page at {site}: nothing was typed.")
    }

    /// The refusal of a page or a frame not on its sites, which `what`
    /// says.
    fn elsewhere(&self, what: &str) -> String {
        let (name, sites) = (&self.name, self.sites.join(", "));
        format!(
            "{name} is typed only on a page of one of its sites, at an \
             https address without a port: {sites}. {what}"
        )
    }
}
