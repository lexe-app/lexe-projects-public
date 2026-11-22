//! The clients' core's logs, at `info` and above, in the browser's console:
//! a line per event, read as the app's Rust lines are.

use std::fmt::{self, Write};

use tracing::{Event, Level, Subscriber, field, level_filters::LevelFilter};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(line: &str);
    #[wasm_bindgen(js_namespace = console, js_name = warn)]
    fn console_warn(line: &str);
    #[wasm_bindgen(js_namespace = console, js_name = info)]
    fn console_info(line: &str);
}

pub(crate) fn init() {
    let layer = ConsoleLayer.with_filter(LevelFilter::INFO);
    let subscriber = tracing_subscriber::registry().with(layer);
    let _ = tracing::subscriber::set_global_default(subscriber);
}

/// Prints each event to the console, at its level.
struct ConsoleLayer;

impl<S: Subscriber> Layer<S> for ConsoleLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let mut line = String::new();
        format_event(&mut line, event)
            .expect("Writing to a String doesn't fail");
        match *event.metadata().level() {
            Level::ERROR => console_error(&line),
            Level::WARN => console_warn(&line),
            _ => console_info(&line),
        }
    }
}

/// `1682371943.448  INFO lexe_bot_client::remote::cloud: Opened key=value`.
fn format_event(buf: &mut String, event: &Event<'_>) -> fmt::Result {
    let secs = js_sys::Date::now() / 1000.0;
    let meta = event.metadata();
    let level = meta.level().as_str();
    // INFO and WARN are padded, so the messages line up.
    let pad = if level.len() == 4 { " " } else { "" };
    let target = meta.target();
    write!(buf, "{secs:.03} {pad}{level} {target}:")?;
    event.record(&mut FieldVisitor(buf));
    Ok(())
}

/// Writes an event's message, then its other fields as `name=value`.
struct FieldVisitor<'a>(&'a mut String);

impl field::Visit for FieldVisitor<'_> {
    fn record_str(&mut self, field: &field::Field, value: &str) {
        // The message unquoted, other strings quoted.
        if field.name() == "message" {
            self.record_debug(field, &format_args!("{value}"));
        } else {
            self.record_debug(field, &value);
        }
    }

    fn record_debug(&mut self, field: &field::Field, value: &dyn fmt::Debug) {
        let _ = match field.name() {
            "message" => write!(self.0, " {value:?}"),
            name => write!(self.0, " {name}={value:?}"),
        };
    }
}
