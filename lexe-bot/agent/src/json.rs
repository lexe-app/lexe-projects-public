//! JSON that others wrote.

use serde_json::error::Category;

/// Why reading others' JSON failed with `e`, quoting none of it. serde_json
/// quotes a value of the wrong type or an unknown variant, which may be a
/// token or a message's text, so such an error gives only where it was.
pub fn error(e: &serde_json::Error) -> String {
    match e.classify() {
        Category::Data => {
            let (line, column) = (e.line(), e.column());
            format!("unexpected JSON at line {line} column {column}")
        }
        Category::Io | Category::Syntax | Category::Eof => e.to_string(),
    }
}
