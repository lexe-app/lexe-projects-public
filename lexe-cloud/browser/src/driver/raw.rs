//! The steps of the feature `raw-page`, which give the caller the page as it
//! is, beyond the lines a read makes of it: a picture of it, what a script of
//! the caller's gives in it, and whether a selector matches in it. Each
//! reaches what the lines leave out, a password field's value among it, so
//! lexe.bot's agent, which turns the feature on nowhere, has none of them
//! (the crate's promises).

use serde_json::Value;

use super::*;
use crate::cdp::raw;

#[cfg(test)]
mod test;

impl Driver {
    /// The tallest picture of a whole page, in CSS pixels: what is below is
    /// left out.
    pub const MAX_SHOT_HEIGHT: f64 = 16_384.0;
    /// The widest picture of a whole page, in CSS pixels: what is to the
    /// right is left out.
    pub const MAX_SHOT_WIDTH: f64 = 4_096.0;
    /// The longest script, in bytes.
    pub const MAX_SCRIPT: usize = 64 << 10;
    /// The longest selector, in bytes.
    pub const MAX_SELECTOR: usize = 1 << 10;
    /// How long a script may run, not counting its wait for a promise,
    /// within [`Driver::COMMAND_TIMEOUT`], which bounds the wait too.
    const EVAL_TIMEOUT: Duration = Duration::from_secs(25);
    /// The most characters of what a script threw that are told.
    const MAX_THROWN: usize = 2_000;

    /// A PNG of the page in `session`'s tab, as the browser's base64: of
    /// what shows, or, if `full`, of the whole page, to
    /// [`Self::MAX_SHOT_WIDTH`] by [`Self::MAX_SHOT_HEIGHT`]. A page whose
    /// size isn't a positive number of pixels each way is refused.
    pub async fn screenshot(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        full: bool,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<String, DriverError> {
        let shoot = async |cdp: &Cdp, on: &SessionId| {
            let on = Some(on);
            let clip = match full {
                true => {
                    let size = cdp.call(on, &raw::GetContentSize {}).await;
                    let size = size.map_err(helpers::failed)?.css_content_size;
                    let sized = |n: f64| n.is_finite() && n > 0.0;
                    if !sized(size.width) || !sized(size.height) {
                        let why = "The page has no size to take a picture of.";
                        return Err(DriverError::Failed(why.to_owned()));
                    }
                    Some(raw::Clip {
                        x: 0.0,
                        y: 0.0,
                        width: size.width.min(Self::MAX_SHOT_WIDTH),
                        height: size.height.min(Self::MAX_SHOT_HEIGHT),
                        scale: 1.0,
                    })
                }
                false => None,
            };
            let capture = raw::CaptureScreenshot {
                format: "png",
                clip,
                capture_beyond_viewport: full,
            };
            let shot = cdp.call(on, &capture).await.map_err(helpers::failed)?;
            Ok(shot.data)
        };
        self.in_tab(computer, session, say, shoot).await
    }

    /// What `script` gives in the main frame of the page in `session`'s
    /// tab, as JSON, once a promise it gives settles: `null` for
    /// `undefined`, and a string for what has no JSON, as `NaN`. Fails with
    /// what it threw.
    pub async fn eval(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        script: String,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Value, DriverError> {
        if script.len() > Self::MAX_SCRIPT {
            let max = Self::MAX_SCRIPT;
            let why = format!("A script is {max} bytes at most.");
            return Err(DriverError::Failed(why));
        }
        let evaluate = async move |cdp: &Cdp, on: &SessionId| {
            let evaluate = raw::Evaluate {
                expression: script,
                return_by_value: true,
                await_promise: true,
                user_gesture: false,
                timeout: Self::EVAL_TIMEOUT.as_secs_f64() * 1000.0,
            };
            let evaluated = cdp.call(Some(on), &evaluate).await;
            let evaluated = evaluated.map_err(helpers::failed)?;
            if let Some(thrown) = evaluated.exception_details {
                let exception = thrown.exception.and_then(|e| e.description);
                let thrown = exception.unwrap_or(thrown.text);
                let thrown = helpers::cut(&thrown, Self::MAX_THROWN);
                let why = format!("The script threw: {thrown}");
                return Err(DriverError::Failed(why));
            }
            let result = evaluated.result;
            let unserializable = result.unserializable_value.map(Value::String);
            Ok(result.value.or(unserializable).unwrap_or(Value::Null))
        };
        self.in_tab(computer, session, say, evaluate).await
    }

    /// Whether `selector` matches a node of the main frame of the page in
    /// `session`'s tab.
    pub async fn selects(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        selector: &str,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<bool, DriverError> {
        if selector.len() > Self::MAX_SELECTOR {
            let max = Self::MAX_SELECTOR;
            let why = format!("A selector is {max} bytes at most.");
            return Err(DriverError::Failed(why));
        }
        let select = async |cdp: &Cdp, on: &SessionId| {
            let on = Some(on);
            let document = cdp.call(on, &raw::GetDocument { depth: 0 }).await;
            let root = document.map_err(helpers::failed)?.root.node_id;
            let query = raw::QuerySelector {
                node_id: root,
                selector: selector.to_owned(),
            };
            match cdp.call(on, &query).await {
                Ok(selected) => Ok(selected.node_id.0 != 0),
                Err(CdpError::Refused { message, .. })
                    if message.contains("while querying") =>
                {
                    let why = "The browser can't read that selector.";
                    Err(DriverError::Failed(why.to_owned()))
                }
                Err(error) => Err(helpers::failed(error)),
            }
        };
        self.in_tab(computer, session, say, select).await
    }

    /// Calls `call` with the browser and the DevTools session of
    /// `session`'s tab, as a call of the driver's.
    async fn in_tab<T>(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        say: &mut (dyn FnMut(&str) + Send),
        call: impl AsyncFnOnce(&Cdp, &SessionId) -> Result<T, DriverError>,
    ) -> Result<T, DriverError> {
        let mut using = self.using_for(computer, session, say).await?;
        let answer = async {
            let open = using.open();
            let target = open.session_tab(session).await?;
            let target = target.ok_or_else(|| open.words.no_tab())?;
            let on = open.tab(&target)?.session.clone();
            call(&open.cdp, &on).await
        }
        .await;
        using.keep(computer).await;
        self.worded(answer)
    }
}
