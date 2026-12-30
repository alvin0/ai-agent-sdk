pub(super) mod utf8;

use super::{SseError, SseEvent, SseLimits};
use std::{collections::VecDeque, fmt};

// The pull API needs owned events. A byte packet can consume them in place
// and give back a scratch buffer for the next frame in this chunk.
pub(super) trait EventSink {
    fn emit(&mut self, event: SseEvent, data_chars: usize) -> Result<(), SseError>;

    fn buffer(&mut self) -> String {
        String::new()
    }
}

impl EventSink for VecDeque<SseEvent> {
    fn emit(&mut self, event: SseEvent, _: usize) -> Result<(), SseError> {
        self.push_back(event);
        Ok(())
    }
}

#[derive(Clone, Default, serde::Deserialize, serde::Serialize)]
pub(super) struct Parser {
    decoder: utf8::Decoder,
    lines: Lines,
}

impl Parser {
    pub(super) fn new(limits: &SseLimits) -> Self {
        Self {
            lines: Lines {
                max_events: limits.max_events,
                max_chars: limits.max_event_chars,
                ..Lines::default()
            },
            ..Self::default()
        }
    }

    pub(super) fn feed(
        &mut self,
        bytes: &[u8],
        pending: &mut impl EventSink,
        on_comment: &mut impl FnMut(),
    ) -> Result<(), SseError> {
        let text = self.decoder.decode(bytes);
        self.lines.feed(&text, pending, on_comment)
    }

    // At EOF only an incomplete UTF-8 scalar can change limit accounting.
    pub(super) fn eof_fault(&self) -> Option<SseError> {
        if !self.decoder.has_tail() {
            return None;
        }
        self.clone().finish(&mut VecDeque::new()).err()
    }

    pub(super) fn finish(&mut self, pending: &mut impl EventSink) -> Result<(), SseError> {
        if self.decoder.has_tail() {
            self.lines.feed("\u{fffd}", pending, &mut || {})?;
        }
        // An unterminated event is discarded at EOF.
        Ok(())
    }
}

#[derive(Clone, Default, serde::Deserialize, serde::Serialize)]
struct Lines {
    max_events: usize,
    max_chars: usize,
    fed: bool,
    skip_lf: bool,
    skip_line: bool,
    line: String,
    line_chars: usize,
    event: Option<String>,
    data: Option<String>,
    data_chars: usize,
    emitted: usize,
}

impl Lines {
    fn feed(
        &mut self,
        mut text: &str,
        pending: &mut impl EventSink,
        on_comment: &mut impl FnMut(),
    ) -> Result<(), SseError> {
        if !self.fed {
            text = text
                .strip_prefix('\u{feff}')
                .or_else(|| text.strip_prefix("\u{ef}\u{bb}\u{bf}"))
                .unwrap_or(text);
            self.fed = true;
        }
        // Split the common LF and CRLF forms with the byte search. A CR
        // inside the line still terminates a field, including at a read
        // boundary. Keep that path shared with the incremental decoder.
        for line in text.split_inclusive('\n') {
            self.line_piece(line, pending, on_comment)?;
        }
        if self.line_chars.saturating_add(self.data_chars) > self.max_chars {
            return Err(limit_error(Limit::Characters));
        }
        Ok(())
    }

    fn line_piece(
        &mut self,
        line: &str,
        pending: &mut impl EventSink,
        on_comment: &mut impl FnMut(),
    ) -> Result<(), SseError> {
        if let Some(body) = line.strip_suffix('\n') {
            let content = body.strip_suffix('\r').unwrap_or(body);
            if !content.as_bytes().contains(&b'\r') {
                return self.terminated((body, content), pending, on_comment);
            }
        }
        for piece in line.split_inclusive(['\r', '\n']) {
            self.piece(piece, pending, on_comment)?;
        }
        Ok(())
    }

    fn terminated(
        &mut self,
        (body, content): (&str, &str),
        pending: &mut impl EventSink,
        on_comment: &mut impl FnMut(),
    ) -> Result<(), SseError> {
        if std::mem::take(&mut self.skip_lf) && body.is_empty() {
            return Ok(());
        }
        self.complete_line(content, pending, on_comment)
    }

    fn piece(
        &mut self,
        piece: &str,
        pending: &mut impl EventSink,
        on_comment: &mut impl FnMut(),
    ) -> Result<(), SseError> {
        let skip_lf = std::mem::replace(&mut self.skip_lf, piece.ends_with('\r'));
        if skip_lf && piece == "\n" {
            return Ok(());
        }
        if let Some(content) = piece.strip_suffix(['\r', '\n']) {
            self.complete_line(content, pending, on_comment)?;
        } else if !self.skip_line {
            self.store_partial_line(piece);
        }
        Ok(())
    }

    fn store_partial_line(&mut self, piece: &str) {
        self.line.push_str(piece);
        self.line_chars = self.line_chars.saturating_add(utf16_length(piece));
        if !could_be_field(&self.line) {
            self.line.clear();
            self.line_chars = 0;
            self.skip_line = true;
        }
    }

    fn complete_line(
        &mut self,
        content: &str,
        pending: &mut impl EventSink,
        on_comment: &mut impl FnMut(),
    ) -> Result<(), SseError> {
        if std::mem::take(&mut self.skip_line) {
            return Ok(());
        }
        self.line_chars = 0;
        if self.line.is_empty() {
            self.handle_line(content, pending, on_comment)
        } else {
            let mut line = std::mem::take(&mut self.line);
            line.push_str(content);
            self.handle_line(&line, pending, on_comment)?;
            line.clear();
            self.line = line;
            Ok(())
        }
    }

    fn handle_line(
        &mut self,
        line: &str,
        pending: &mut impl EventSink,
        on_comment: &mut impl FnMut(),
    ) -> Result<(), SseError> {
        if line.is_empty() {
            return self.dispatch(pending);
        }
        if line.starts_with(':') {
            on_comment();
            return Ok(());
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => self.event = (!value.is_empty()).then(|| value.to_owned()),
            "data" => {
                self.data_chars = self
                    .data_chars
                    .saturating_add(utf16_length(value))
                    .saturating_add(usize::from(self.data.is_some()));
                if let Some(data) = &mut self.data {
                    data.push('\n');
                    data.push_str(value);
                } else {
                    let mut data = pending.buffer();
                    data.push_str(value);
                    self.data = Some(data);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn dispatch(&mut self, pending: &mut impl EventSink) -> Result<(), SseError> {
        let event = self.event.take();
        let data_chars = std::mem::take(&mut self.data_chars);
        if let Some(data) = self.data.take() {
            self.emitted = self
                .emitted
                .checked_add(1)
                .filter(|count| *count <= self.max_events)
                .ok_or_else(|| limit_error(Limit::Events))?;
            if data_chars > self.max_chars {
                return Err(limit_error(Limit::Characters));
            }
            pending.emit(SseEvent { event, data }, data_chars)?;
        }
        Ok(())
    }
}

fn could_be_field(line: &str) -> bool {
    line.starts_with(':')
        || ["data", "event", "id", "retry"].iter().any(|field| {
            field.starts_with(line) || line.strip_prefix(field).is_some_and(|suffix| suffix.starts_with(':'))
        })
}

enum Limit {
    Characters,
    Events,
}

impl fmt::Display for Limit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Characters => "character",
            Self::Events => "event-count",
        })
    }
}

fn limit_error(kind: Limit) -> SseError {
    SseError::new(
        "HTTP_SSE_LIMIT_EXCEEDED",
        format!("provider SSE event buffer {kind} limit exceeded"),
    )
}

fn utf16_length(text: &str) -> usize {
    // Valid UTF-8 has one UTF-16 unit per leading byte, plus a second
    // unit for each four-byte scalar. Count 10xxxxxx and 1111xxxx lanes.
    const HIGH: u64 = 0x8080_8080_8080_8080;
    let (words, tail) = text.as_bytes().as_chunks::<8>();
    let mut length = text.len();
    for word in words {
        let bits = u64::from_ne_bytes(*word);
        if bits & HIGH != 0 {
            let pair = bits & (bits << 1);
            let continuation = (bits & !pair) & HIGH;
            let four = pair & (pair << 2) & HIGH;
            length -= continuation.count_ones() as usize;
            length += four.count_ones() as usize;
        }
    }
    for &byte in tail {
        length -= usize::from(byte & 0xc0 == 0x80);
        length += usize::from(byte >= 0xf0);
    }
    length
}

#[cfg(test)]
mod tests {
    use super::{Parser, SseLimits, VecDeque};

    #[test]
    fn counts_utf16_across_word_and_tail_boundaries() {
        for prefix in 0..16 {
            for repeat in 0..16 {
                let value = "x".repeat(prefix) + &"aé漢🧪\u{10ffff}".repeat(repeat);
                assert_eq!(super::utf16_length(&value), value.encode_utf16().count());
            }
        }
    }

    #[test]
    fn counts_utf16_units_and_multiline_separators_at_the_character_limit() {
        for text in ["", "ASCII", "é", "🧪", "ä🧪a"] {
            for second in ["x", "👋", ""] {
                assert_limits(text, second);
            }
        }
    }

    fn assert_limits(text: &str, second: &str) {
        let event = format!("data: {text}\r\ndata: {second}\r\n\r\n");
        let units = text.encode_utf16().count() + second.encode_utf16().count() + 1;
        for limit in [units - 1, units, units + 1] {
            let mut parser = Parser::new(&SseLimits {
                max_event_chars: limit,
                ..SseLimits::default()
            });
            let mut pending = VecDeque::new();
            let result = parser.feed(event.as_bytes(), &mut pending, &mut || {});
            assert_eq!(result.is_ok(), limit >= units);
            assert_eq!(pending.len(), usize::from(result.is_ok()));
            if let Err(error) = result {
                assert_eq!(error.code.as_ref(), "HTTP_SSE_LIMIT_EXCEEDED");
            }
        }
    }
}
