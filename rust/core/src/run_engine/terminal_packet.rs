//! Compact transport for an attached session's final publication. Compare
//! serialized string values, never keys or substrings. JSON produced by serde
//! contains only finite numbers (non-finite floats become null), so 1e999
//! unambiguously identifies the shared value in the private envelope.
use super::wire::WireFault;
use serde::Serialize;
use serde_json::ser::{CharEscape, CompactFormatter, Formatter};
use std::io::{self, Write};

pub(super) struct Body {
    pub(super) literal: String,
    pub(super) bytes: usize,
}

impl Body {
    pub(super) fn new(text: &str) -> Result<Self, WireFault> {
        // Leave room for the small response and event descriptors. In
        // particular the closing quote must not double a large ASCII body.
        let mut encoded = Vec::with_capacity(text.len().saturating_add(8192));
        serde_json::to_writer(&mut encoded, text).map_err(WireFault::Output)?;
        let literal = String::from_utf8(encoded).map_err(|_| WireFault::Run(super::Fault::HostFailure))?;
        let bytes = if literal.contains(crate::js_json_utf16::MARKER) {
            crate::js_json_utf16::decode_with(literal.clone(), true).len()
        } else {
            literal.len()
        };
        Ok(Self { literal, bytes })
    }

    pub(super) fn encode(&self, value: &impl Serialize, target: &mut Vec<u8>) -> Result<usize, WireFault> {
        let mut count = 0;
        let formatter = References {
            literal: self.literal.as_bytes(),
            prefix: None,
            key: false,
            count: &mut count,
        };
        value
            .serialize(&mut serde_json::Serializer::with_formatter(target, formatter))
            .map_err(WireFault::Output)?;
        // wire::encoded_bytes charges non-finite numbers as JSON null.
        Ok(count.saturating_mul(self.bytes.saturating_sub(4)))
    }
}

struct References<'a> {
    literal: &'a [u8],
    prefix: Option<usize>,
    key: bool,
    count: &'a mut usize,
}

impl References<'_> {
    // Until a mismatch the dictionary already owns the entire prefix.
    fn fragment<W: Write + ?Sized>(&mut self, w: &mut W, bytes: &[u8]) -> io::Result<()> {
        if let Some(n) = self.prefix {
            if self.literal.get(n..).is_some_and(|rest| rest.starts_with(bytes)) {
                self.prefix = Some(n + bytes.len());
                return Ok(());
            }
            w.write_all(self.literal.get(..n).unwrap_or_default())?;
            self.prefix = None;
        }
        w.write_all(bytes)
    }
}

impl Formatter for References<'_> {
    fn begin_object_key<W: Write + ?Sized>(&mut self, w: &mut W, first: bool) -> io::Result<()> {
        self.key = true;
        CompactFormatter.begin_object_key(w, first)
    }
    fn end_object_key<W: Write + ?Sized>(&mut self, _: &mut W) -> io::Result<()> {
        self.key = false;
        Ok(())
    }
    fn begin_string<W: Write + ?Sized>(&mut self, w: &mut W) -> io::Result<()> {
        self.prefix = (!self.key).then_some(0);
        self.fragment(w, b"\"")
    }
    fn write_string_fragment<W: Write + ?Sized>(&mut self, w: &mut W, s: &str) -> io::Result<()> {
        self.fragment(w, s.as_bytes())
    }
    fn write_char_escape<W: Write + ?Sized>(&mut self, w: &mut W, c: CharEscape) -> io::Result<()> {
        let mut bytes = [0; 6];
        let mut slice = bytes.as_mut_slice();
        CompactFormatter.write_char_escape(&mut slice, c)?;
        let n = 6 - slice.len();
        self.fragment(w, bytes.get(..n).unwrap_or_default())
    }
    fn end_string<W: Write + ?Sized>(&mut self, w: &mut W) -> io::Result<()> {
        if let Some(n) = self.prefix.take() {
            if n + 1 == self.literal.len() {
                *self.count += 1;
                return w.write_all(b"1e999");
            }
            w.write_all(self.literal.get(..n).unwrap_or_default())?;
        }
        CompactFormatter.end_string(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn matches_only_whole_string_values_and_preserves_public_width() -> Result<(), WireFault> {
        for text in ["final", "x\n\"\\\u{0000}雪", "\t🙂", "1e999"] {
            let body = Body::new(text)?;
            let value = json!({(text):[text,format!("{text}y"),"fin",true,1e-6,text]});
            let raw = serde_json::to_string(&value).map_err(WireFault::Output)?;
            let mut bytes = vec![];
            let extra = body.encode(&value, &mut bytes)?;
            let compact = String::from_utf8_lossy(&bytes);
            assert!(compact.starts_with(&format!("{{{}:[1e999,", body.literal)));
            assert!(compact.ends_with(",1e999]}"));
            assert_eq!(
                crate::run_engine::wire::encoded_bytes(&compact) + extra,
                crate::run_engine::wire::encoded_bytes(&raw)
            );
        }
        Ok(())
    }
}
