use std::{borrow::Cow, str};

#[derive(Clone, Default, serde::Deserialize, serde::Serialize)]
pub(super) struct Decoder {
    tail: Vec<u8>,
    started: bool,
}

impl Decoder {
    pub(super) fn decode<'a>(&mut self, bytes: &'a [u8]) -> Cow<'a, str> {
        let decoded = if self.tail.is_empty() {
            decode(bytes, &mut self.tail)
        } else {
            let mut joined = std::mem::take(&mut self.tail);
            joined.extend_from_slice(bytes);
            Cow::Owned(decode(&joined, &mut self.tail).into_owned())
        };
        if self.started || decoded.is_empty() {
            return decoded;
        }
        self.started = true;
        match decoded.strip_prefix('\u{feff}') {
            Some(text) => Cow::Owned(text.to_owned()),
            None => decoded,
        }
    }

    pub(super) fn has_tail(&self) -> bool {
        !self.tail.is_empty()
    }
}

fn decode<'a>(mut bytes: &'a [u8], tail: &mut Vec<u8>) -> Cow<'a, str> {
    let mut decoded = String::new();
    loop {
        match str::from_utf8(bytes) {
            Ok(text) if decoded.is_empty() => return Cow::Borrowed(text),
            Ok(text) => {
                decoded.push_str(text);
                return Cow::Owned(decoded);
            }
            Err(error) => {
                let Some((prefix, rest)) = bytes.split_at_checked(error.valid_up_to()) else {
                    return Cow::Owned(decoded);
                };
                let text = str::from_utf8(prefix).unwrap_or_default();
                let Some(error_len) = error.error_len() else {
                    tail.extend_from_slice(rest);
                    return append(decoded, text);
                };
                decoded.push_str(text);
                decoded.push('\u{fffd}');
                bytes = rest.get(error_len..).unwrap_or_default();
            }
        }
    }
}

fn append(mut decoded: String, text: &str) -> Cow<'_, str> {
    if decoded.is_empty() {
        Cow::Borrowed(text)
    } else {
        decoded.push_str(text);
        Cow::Owned(decoded)
    }
}
