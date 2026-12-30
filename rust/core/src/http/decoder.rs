use super::{
    SseError, SseEvent, SseLimits,
    parser::{EventSink, Parser},
};
#[cfg(feature = "wire-openai-chat-completions")]
use std::collections::VecDeque;

mod layout;
use layout::{CARRY_BYTES, EVENT_BYTES, HEADER_BYTES, MISSING_NAME, RESUME, WORD};

pub struct SseDecoder {
    parser: Option<Parser>,
}

impl SseDecoder {
    pub fn new(limits: &SseLimits) -> Self {
        Self {
            parser: Some(Parser::new(limits)),
        }
    }

    pub fn from_json(limits: &str) -> serde_json::Result<Self> {
        if let Some(saved) = limits.strip_prefix('@') {
            return Ok(Self {
                parser: Some(serde_json::from_str(saved)?),
            });
        }
        let limits = serde_json::from_str(limits)?;
        Ok(Self::new(&limits))
    }

    /// Frame a network read in one operation, including the continuation and
    /// any deferred EOF fault. An unfinished large event switches to an owned
    /// decoder on its next read to bound copying across adversarial splits.
    pub fn read_packet(state: &str, input: &[u8]) -> Result<Vec<u8>, SseError> {
        let mut decoder =
            Self::from_json(state).map_err(|error| SseError::new("HTTP_SSE_INVALID", error.to_string()))?;
        let (comments, events) = decoder.decode(Some(input), Packet::default(), |count, events| Ok((count, events)))?;
        let mut result = vec![0_u8; CARRY_BYTES];
        if let Some(parser) = decoder.parser {
            let carry =
                serde_json::to_vec(&parser).map_err(|error| SseError::new("HTTP_SSE_INVALID", error.to_string()))?;
            let body = events
                .as_ref()
                .map_or(0, |packet| packet.payload.len() + packet.lengths.len());
            result.reserve_exact(1 + carry.len() + HEADER_BYTES + body);
            result.push(b'@');
            result.extend(carry);
            let len = extent(result.len() - CARRY_BYTES)?;
            let next = if len > 8192 { len | RESUME } else { len };
            result
                .get_mut(..WORD)
                .ok_or_else(closed)?
                .copy_from_slice(&next.to_le_bytes());
            if let Some(error) = parser.eof_fault() {
                result.extend(error.message.as_bytes());
                result
                    .get_mut(WORD..CARRY_BYTES)
                    .ok_or_else(closed)?
                    .copy_from_slice(&extent(error.message.len())?.to_le_bytes());
            }
        }
        append_packet(result, comments, events)
    }

    /// Return typed SSE events from a read. Pass None for the final EOF.
    pub fn events(&mut self, input: Option<&[u8]>) -> Result<std::collections::VecDeque<SseEvent>, SseError> {
        self.observed_events(input, &mut 0)
    }

    /// Decode one read and report comment activity, including comments before a limit failure.
    pub fn observed_events(
        &mut self,
        input: Option<&[u8]>,
        comments: &mut usize,
    ) -> Result<std::collections::VecDeque<SseEvent>, SseError> {
        self.decode(input, std::collections::VecDeque::new(), |count, result| {
            *comments = count;
            result
        })
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<u8>, SseError> {
        self.decode(Some(bytes), Packet::default(), packet)
    }

    pub fn finish(&mut self) -> Result<Vec<u8>, SseError> {
        self.decode(None, Packet::default(), packet)
    }

    fn decode<S: EventSink, R>(
        &mut self,
        input: Option<&[u8]>,
        mut events: S,
        encode: impl FnOnce(usize, Result<S, SseError>) -> Result<R, SseError>,
    ) -> Result<R, SseError> {
        let mut parser = self.parser.take().ok_or_else(closed)?;
        let mut comments = 0;
        let result = if let Some(bytes) = input {
            let result = parser.feed(bytes, &mut events, &mut || comments += 1);
            if result.is_ok() {
                self.parser = Some(parser);
            }
            result
        } else {
            parser.finish(&mut events)
        };
        encode(comments, result.map(|()| events))
    }

    /// Translate before leaving Rust. Keep the same comment count, limit
    /// errors and end-of-stream truncation semantics as the event packet.
    #[cfg(feature = "wire-openai-chat-completions")]
    pub(crate) fn translate(
        &mut self,
        input: Option<&[u8]>,
        translate: impl FnOnce(VecDeque<SseEvent>) -> String,
    ) -> Result<Vec<u8>, SseError> {
        self.decode(input, VecDeque::new(), |comments, result| {
            let events = match result {
                Ok(events) if !events.is_empty() => events,
                other => return packet(comments, other.map(|_| Packet::default())),
            };
            let count = extent(events.len())?;
            let data = translate(events);
            let mut bytes = Vec::with_capacity(12 + data.len());
            bytes.extend(0_u32.to_le_bytes());
            bytes.extend(extent(comments)?.to_le_bytes());
            bytes.extend(count.to_le_bytes());
            bytes.extend(data.as_bytes());
            Ok(bytes)
        })
    }
}

fn closed() -> SseError {
    SseError::new("HTTP_SSE_DECODER_CLOSED", "provider SSE decoder is closed")
}

fn extent(length: usize) -> Result<u32, SseError> {
    u32::try_from(length)
        .ok()
        .filter(|&length| length != MISSING_NAME)
        .ok_or_else(|| SseError::new("HTTP_SSE_LIMIT_EXCEEDED", "provider SSE packet limit exceeded"))
}

fn field_length(text: &str) -> Result<u32, SseError> {
    extent(if text.is_ascii() {
        text.len()
    } else {
        text.encode_utf16().count()
    })
}

#[derive(Default)]
struct Packet {
    lengths: Vec<u8>,
    payload: Vec<u8>,
    scratch: String,
}

impl EventSink for Packet {
    fn buffer(&mut self) -> String {
        std::mem::take(&mut self.scratch)
    }

    fn emit(&mut self, event: SseEvent, data_chars: usize) -> Result<(), SseError> {
        let name = if let Some(name) = event.event {
            self.payload.extend(name.as_bytes());
            field_length(&name)?
        } else {
            MISSING_NAME
        };
        self.lengths.extend(name.to_le_bytes());
        self.lengths.extend(extent(data_chars)?.to_le_bytes());
        self.payload.extend(event.data.as_bytes());
        self.scratch = event.data;
        self.scratch.clear();
        Ok(())
    }
}

// Each packet starts with little-endian u32 status, comments and event count.
// Successful packets have pairs of UTF-16 lengths followed by concatenated UTF-8.
// Failed packets carry the UTF-8 diagnostic after the header.
fn packet(comments: usize, result: Result<Packet, SseError>) -> Result<Vec<u8>, SseError> {
    append_packet(Vec::new(), comments, result)
}

fn append_packet(mut bytes: Vec<u8>, comments: usize, result: Result<Packet, SseError>) -> Result<Vec<u8>, SseError> {
    let comments = extent(comments)?;
    let events = match result {
        Ok(events) => events,
        Err(error) => {
            bytes.extend(1_u32.to_le_bytes());
            bytes.extend(comments.to_le_bytes());
            bytes.extend(0_u32.to_le_bytes());
            bytes.extend(error.message.as_bytes());
            return Ok(bytes);
        }
    };
    bytes.reserve_exact(
        HEADER_BYTES
            .saturating_add(events.lengths.len())
            .saturating_add(events.payload.len()),
    );
    bytes.extend(0_u32.to_le_bytes());
    bytes.extend(comments.to_le_bytes());
    bytes.extend(extent(events.lengths.len() / EVENT_BYTES)?.to_le_bytes());
    bytes.extend(events.lengths);
    bytes.extend(events.payload);
    Ok(bytes)
}

/// Borrow the event data fields from a successful packet after verifying its entire layout.
#[cfg(any(test, feature = "wire-openai-chat-completions"))]
pub(crate) fn packet_data(bytes: &[u8]) -> Option<Vec<&str>> {
    let (header, body) = bytes.split_at_checked(HEADER_BYTES)?;
    let [status, _, count] = header.as_chunks::<4>().0 else {
        return None;
    };
    if u32::from_le_bytes(*status) != 0 {
        return None;
    }
    let count = usize::try_from(u32::from_le_bytes(*count)).ok()?;
    let (records, body) = body.split_at_checked(count.checked_mul(EVENT_BYTES)?)?;
    let mut body = std::str::from_utf8(body).ok()?;
    let mut data = Vec::with_capacity(count);
    for record in records.as_chunks::<EVENT_BYTES>().0 {
        let [name, length] = record.as_chunks::<4>().0 else {
            return None;
        };
        let name = u32::from_le_bytes(*name);
        if name != MISSING_NAME {
            (_, body) = split_utf16(body, name)?;
        }
        let (event, rest) = split_utf16(body, u32::from_le_bytes(*length))?;
        data.push(event);
        body = rest;
    }
    body.is_empty().then_some(data)
}

#[cfg(any(test, feature = "wire-openai-chat-completions"))]
fn split_utf16(text: &str, length: u32) -> Option<(&str, &str)> {
    let limit = usize::try_from(length).ok()?;
    if text.get(..limit).is_some_and(str::is_ascii) {
        return text.split_at_checked(limit);
    }
    let mut width = 0;
    for (offset, character) in text.char_indices() {
        width += character.len_utf16();
        match width.cmp(&limit) {
            std::cmp::Ordering::Less => {}
            std::cmp::Ordering::Equal => return text.split_at_checked(offset + character.len_utf8()),
            std::cmp::Ordering::Greater => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{SseDecoder, SseError, SseLimits, packet_data};

    #[test]
    fn every_split_preserves_multiline_event_payloads() -> Result<(), SseError> {
        let wire = concat!(
            "\u{feff}: comment\r\nevent: custom\r\ndata: first🧪\r\ndata: second\r\n\r\n",
            "data: tail\r\n\r\ndata: incomplete\r\n",
        );
        let bytes = wire.as_bytes();
        for cut in 0..=bytes.len() {
            let mut decoder = SseDecoder::new(&SseLimits::default());
            let (prefix, suffix) = bytes.split_at(cut);
            let packets = [decoder.push(prefix)?, decoder.push(suffix)?, decoder.finish()?];
            let events = packets
                .iter()
                .map(|packet| packet_data(packet))
                .collect::<Option<Vec<_>>>()
                .map(|batches| batches.into_iter().flatten().collect::<Vec<_>>());
            assert_eq!(events, Some(vec!["first🧪\nsecond", "tail"]), "split at {cut}");
        }
        Ok(())
    }

    #[test]
    fn event_limit_fault_keeps_activity_and_discards_partial_batch() -> Result<(), SseError> {
        let mut decoder = SseDecoder::new(&SseLimits {
            max_events: 1,
            ..SseLimits::default()
        });
        let packet = decoder.push(b": active\ndata: first\n\ndata: second\n\n")?;
        let (words, _) = packet.as_chunks::<4>();
        let header = words
            .iter()
            .take(3)
            .copied()
            .map(u32::from_le_bytes)
            .collect::<Vec<_>>();
        assert_eq!(header, [1, 1, 0]);
        assert!(matches!(decoder.push(b""), Err(error) if &*error.code == "HTTP_SSE_DECODER_CLOSED"));
        Ok(())
    }
    #[test]
    fn borrowed_data_keeps_names_empty_fields_and_non_bmp_characters() -> Result<(), SseError> {
        let mut decoder = SseDecoder::new(&SseLimits::default());
        let bytes = decoder.push("event: tên🧪\ndata: one🧪\n\ndata:\n\ndata: last\n\n".as_bytes())?;
        assert_eq!(packet_data(&bytes), Some(vec!["one🧪", "", "last"]));
        for end in 0..bytes.len() {
            assert!(bytes.get(..end).and_then(packet_data).is_none());
        }
        let mut extra = bytes;
        extra.push(0);
        assert!(packet_data(&extra).is_none());
        Ok(())
    }
}
