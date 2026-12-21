//! Account for the shape serde actually emits, without allocating a JSON
//! copy of each journal row or scanning past every string for numbers.
use super::{WireFault, encode, encoded_bytes};
use serde::Serialize;
use serde_json::ser::{CompactFormatter, Formatter};
use std::io::{self, Write};

#[derive(Default)]
struct Counter(usize);

impl Write for Counter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0 = self.0.saturating_add(data.len());
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Width<'a>(&'a mut bool);

impl Formatter for Width<'_> {
    fn write_number_str<W: ?Sized + Write>(&mut self, out: &mut W, value: &str) -> io::Result<()> {
        if let Ok(number) = value.parse::<f64>() {
            return self.write_f64(out, number);
        }
        *self.0 = true;
        Ok(())
    }

    fn write_f64<W: ?Sized + Write>(&mut self, out: &mut W, value: f64) -> io::Result<()> {
        if value.is_finite() {
            out.write_all(ryu_js::Buffer::new().format(value).as_bytes())
        } else {
            out.write_all(b"null")
        }
    }

    fn write_string_fragment<W: ?Sized + Write>(&mut self, out: &mut W, text: &str) -> io::Result<()> {
        *self.0 |= text.contains(crate::js_json_utf16::MARKER);
        out.write_all(text.as_bytes())
    }

    fn write_raw_fragment<W: ?Sized + Write>(&mut self, _: &mut W, _: &str) -> io::Result<()> {
        *self.0 = true;
        Ok(())
    }

    fn write_i64<W: ?Sized + Write>(&mut self, out: &mut W, value: i64) -> io::Result<()> {
        *self.0 |= value.unsigned_abs() > 9_007_199_254_740_991;
        CompactFormatter.write_i64(out, value)
    }

    fn write_u64<W: ?Sized + Write>(&mut self, out: &mut W, value: u64) -> io::Result<()> {
        *self.0 |= value > 9_007_199_254_740_991;
        CompactFormatter.write_u64(out, value)
    }
}

// The message and journal types use JSON numbers and integer IDs. Protected
// code units, borrowed fragments and lossy integer spellings take the full path.
pub(in crate::run_engine) fn message_bytes(value: &impl Serialize) -> Result<usize, WireFault> {
    let mut fallback = false;
    let mut bytes = Counter::default();
    value
        .serialize(&mut serde_json::Serializer::with_formatter(
            &mut bytes,
            Width(&mut fallback),
        ))
        .map_err(WireFault::Output)?;
    if fallback {
        return Ok(encoded_bytes(&encode(value)?));
    }
    Ok(bytes.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn widths_match_the_journal() -> Result<(), WireFault> {
        for value in [
            json!({"a": [-0.0, 0.0000001, 2.2e25, 1.234, 1e20, 15, -920], "b":"🦋\t\0\n\\\""}),
            json!({"c": [u64::MAX, i64::MIN]}),
            json!("\u{e000}\u{e004}"),
        ] {
            assert_eq!(message_bytes(&value)?, encoded_bytes(&encode(&value)?));
        }
        Ok(())
    }
}
