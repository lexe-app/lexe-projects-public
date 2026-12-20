//! Server-sent events, read as the HTML standard reads them, for what an
//! MCP stream carries: each event's data, the last event's id, and the
//! server's `retry`.

use std::{mem, time::Duration};

#[derive(Debug, Default)]
pub(super) struct Events {
    /// The bytes of the line being read.
    line: Vec<u8>,
    /// The last byte read was a CR, which an LF after doesn't end again.
    after_cr: bool,
    /// The event's data lines, each ended by an LF.
    data: String,
    /// The last `id` read, which the next event takes.
    id: String,
    /// The `id` of the last event, if not empty.
    last_id: String,
    retry: Option<Duration>,
}

impl Events {
    /// Reads `bytes`, and returns the data of each event they end.
    pub(super) fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut ended = Vec::new();
        for &byte in bytes {
            match byte {
                b'\n' if self.after_cr => self.after_cr = false,
                b'\r' | b'\n' => {
                    self.after_cr = byte == b'\r';
                    let line = mem::take(&mut self.line);
                    ended.extend(self.read_line(&line));
                }
                _ => {
                    self.after_cr = false;
                    self.line.push(byte);
                }
            }
        }
        ended
    }

    /// Starts on a stream that resumes this one: the event and line cut
    /// off are dropped, and the last id and `retry` kept.
    pub(super) fn resume(&mut self) {
        self.line.clear();
        self.after_cr = false;
        self.data.clear();
    }

    /// The id of the last event, which a reconnect resumes after.
    pub(super) fn last_id(&self) -> Option<&str> {
        Some(self.last_id.as_str()).filter(|id| !id.is_empty())
    }

    /// The server's last `retry`, the wait before a reconnect.
    pub(super) fn retry(&self) -> Option<Duration> {
        self.retry
    }

    /// Takes a line, returning the event's data if it ends one.
    fn read_line(&mut self, line: &[u8]) -> Option<String> {
        if line.is_empty() {
            return self.dispatch();
        }
        let line = String::from_utf8_lossy(line);
        let (field, value) = match line.split_once(':') {
            Some((field, value)) =>
                (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (&*line, ""),
        };
        match field {
            "data" => {
                self.data.push_str(value);
                self.data.push('\n');
            }
            "id" if !value.contains('\0') => self.id = value.to_owned(),
            "retry" if value.bytes().all(|byte| byte.is_ascii_digit()) =>
                if let Ok(millis) = value.parse() {
                    self.retry = Some(Duration::from_millis(millis));
                },
            // A comment, which starts with a colon, or an unknown field.
            _ => (),
        }
        None
    }

    /// Ends the event: its id becomes the last, and its data, if it has
    /// any, is returned.
    fn dispatch(&mut self) -> Option<String> {
        self.last_id.clone_from(&self.id);
        let mut data = mem::take(&mut self.data);
        data.pop()?;
        Some(data)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn events_are_read_across_chunks_and_line_ends() {
        let stream = ": a comment\r\nid: 1\r\nretry: 250\r\ndata: \r\n\r\n\
                      event: message\ndata: {\"a\":\ndata:1}\n\n\
                      data: last\r\rdata: cut off";
        // Whole, and a byte at a time, which splits each CRLF.
        let mut whole = Events::default();
        let mut bytes = Events::default();
        let at_once = whole.push(stream.as_bytes());
        let one_by_one = stream
            .as_bytes()
            .chunks(1)
            .flat_map(|byte| bytes.push(byte))
            .collect::<Vec<_>>();
        for (events, data) in [(&whole, at_once), (&bytes, one_by_one)] {
            assert_eq!(data, ["", "{\"a\":\n1}", "last"]);
            assert_eq!(events.last_id(), Some("1"));
            assert_eq!(events.retry(), Some(Duration::from_millis(250)));
        }

        // An empty id resets it, and a retry that isn't digits is ignored.
        let mut events = Events::default();
        events.push(b"id: 7\nretry: 1.5\n\nid\ndata: x\n\n");
        assert_eq!(events.last_id(), None);
        assert_eq!(events.retry(), None);
    }
}
