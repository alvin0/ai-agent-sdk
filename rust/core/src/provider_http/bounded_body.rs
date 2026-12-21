//! Validate serialized protocol bodies without constructing a JSON tree.
use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use std::fmt::{self, Formatter};

const MAX_DEPTH: usize = 64;
const MAX_NODES: usize = 200_000;
const MAX_ITEMS: usize = 100_000;
const MAX_KEY_BYTES: usize = 16_384;

pub(crate) fn within_runtime_bounds(body: &str, max_bytes: f64) -> bool {
    let fits = u32::try_from(body.len()).is_ok_and(|length| f64::from(length) <= max_bytes);
    if !fits || !body.starts_with('{') {
        return false;
    }
    let mut decoder = serde_json::Deserializer::from_str(body);
    let mut remaining = MAX_NODES;
    Node {
        remaining: &mut remaining,
        depth: 0,
    }
    .deserialize(&mut decoder)
    .and_then(|()| decoder.end())
    .is_ok()
}

struct Node<'a> {
    remaining: &'a mut usize,
    depth: usize,
}

impl Node<'_> {
    fn child(&mut self) -> Node<'_> {
        Node {
            remaining: self.remaining,
            depth: self.depth + 1,
        }
    }

    fn numeric_token<'de, A: MapAccess<'de>>(self, mut fields: A, count: usize) -> Result<(), A::Error> {
        let scalar = fields.next_value::<String>()?;
        if count != 0
            || self.depth >= MAX_DEPTH
            || *self.remaining == 0
            || !scalar.parse::<f64>().is_ok_and(f64::is_finite)
            || fields.next_key_seed(Key)?.is_some()
        {
            return Err(de::Error::custom("body numeric token requires host validation"));
        }
        // Reserve a child in case this is an actual object key.
        *self.remaining -= 1;
        Ok(())
    }
}

impl<'de> DeserializeSeed<'de> for Node<'_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, decoder: D) -> Result<(), D::Error> {
        if self.depth > MAX_DEPTH || *self.remaining == 0 {
            return Err(de::Error::custom("body exceeds the structural bound"));
        }
        *self.remaining -= 1;
        decoder.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Node<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("a bounded JSON value")
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut fields: A) -> Result<(), A::Error> {
        let mut count = 0;
        while let Some(key) = fields.next_key_seed(Key)? {
            if key == KeyKind::NumericToken {
                return self.numeric_token(fields, count);
            }
            count += 1;
            if count > MAX_ITEMS {
                return Err(de::Error::custom("body exceeds the object field bound"));
            }
            fields.next_value_seed(self.child())?;
        }
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut items: A) -> Result<(), A::Error> {
        let mut count = 0;
        while items.next_element_seed(self.child())?.is_some() {
            count += 1;
            if count > MAX_ITEMS {
                return Err(de::Error::custom("body exceeds the array item bound"));
            }
        }
        Ok(())
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: de::Error>(self, value: f64) -> Result<(), E> {
        if value.is_finite() {
            Ok(())
        } else {
            Err(de::Error::custom("body number is not finite"))
        }
    }
    fn visit_str<E: de::Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }
}

struct Key;

#[derive(PartialEq)]
enum KeyKind {
    Ordinary,
    NumericToken,
}

impl<'de> DeserializeSeed<'de> for Key {
    type Value = KeyKind;

    fn deserialize<D: de::Deserializer<'de>>(self, decoder: D) -> Result<KeyKind, D::Error> {
        decoder.deserialize_str(self)
    }
}

impl Visitor<'_> for Key {
    type Value = KeyKind;

    fn expecting(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("a bounded JSON key")
    }

    fn visit_str<E: de::Error>(self, key: &str) -> Result<KeyKind, E> {
        if key.len() > MAX_KEY_BYTES {
            return Err(de::Error::custom("body key exceeds the byte bound"));
        }
        // Serde visits arbitrary_precision numbers through a synthetic map.
        Ok(if key == "$serde_json::private::Number" {
            KeyKind::NumericToken
        } else {
            KeyKind::Ordinary
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_DEPTH, MAX_ITEMS, MAX_KEY_BYTES, within_runtime_bounds};

    #[test]
    fn checks_boundary_depth_and_byte_limits() {
        for depth in [0, 1, MAX_DEPTH - 2, MAX_DEPTH - 1, MAX_DEPTH] {
            let body = format!(r#"{{"message":{}"é"{} }}"#, "[".repeat(depth), "]".repeat(depth));
            let bytes = f64::from(u32::try_from(body.len()).unwrap_or_default());
            assert_eq!(within_runtime_bounds(&body, bytes), depth < MAX_DEPTH);
            assert!(!within_runtime_bounds(&body, bytes - 1.0));
        }
    }

    #[test]
    fn checks_key_width_array_items_and_grammar() {
        for bytes in [MAX_KEY_BYTES - 1, MAX_KEY_BYTES, MAX_KEY_BYTES + 1] {
            let body = format!(r#"{{"{}":0}}"#, "a".repeat(bytes));
            assert_eq!(within_runtime_bounds(&body, f64::INFINITY), bytes <= MAX_KEY_BYTES);
        }
        for count in [MAX_ITEMS - 1, MAX_ITEMS, MAX_ITEMS + 1] {
            let body = format!(r#"{{"items":[{}null]}}"#, "null,".repeat(count - 1));
            assert_eq!(within_runtime_bounds(&body, f64::INFINITY), count <= MAX_ITEMS);
        }
        assert!(within_runtime_bounds(
            r#"{"temperature":0.000001,"weight":1e21}"#,
            f64::INFINITY
        ));
        assert!(!within_runtime_bounds(r#"{"temperature":1e99999}"#, f64::INFINITY));
        for body in ["[1]", "{", r#"{"key":}"#, r#"{"ok":1}[] "#] {
            assert!(!within_runtime_bounds(body, f64::INFINITY));
        }
    }
}
