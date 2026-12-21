//! A text row has only 2 × 24 × 2 possible event, message and block
//! orders. Encode the permutation directly, without a dynamic table.
use super::{Text, WireFault};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Order(u16);

impl Order {
    pub(super) fn new(kind: &str, [id, role, source]: [&str; 3], [block, text]: [&str; 2]) -> Self {
        // All positions are slices of the same JSON input, including the
        // raw string tokens for id and text (which may contain escapes).
        let content = block.as_ptr().min(text.as_ptr());
        let mut fields = [
            (id.as_ptr(), 0_u16),
            (role.as_ptr(), 1),
            (source.as_ptr(), 2),
            (content, 3),
        ];
        let message_first = fields.iter().any(|(p, _)| *p < kind.as_ptr());
        fields.sort_unstable_by_key(|(ptr, _)| *ptr);
        let flags = u16::from(message_first) | (u16::from(text.as_ptr() < block.as_ptr()) << 1);
        Self(fields.into_iter().fold(flags, |code, (_, field)| (code << 2) | field))
    }

    fn fields(self) -> impl Iterator<Item = u16> {
        [6, 4, 2, 0].into_iter().map(move |shift| (self.0 >> shift) & 3)
    }

    pub(super) fn layout(self) -> super::Order {
        let role = self.fields().position(|field| field == 1).unwrap_or_default();
        let content = self.fields().position(|field| field == 3).unwrap_or_default();
        Some(std::sync::Arc::new(super::super::order::Shape::text(
            self.0 & 256 != 0,
            self.0 & 512 != 0,
            role,
            content,
        )))
    }

    pub(super) fn source_first(self) -> bool {
        self.fields().find(|field| matches!(field, 0 | 2)) == Some(2)
    }
}

impl Text {
    pub(super) fn write(&self, out: &mut Vec<u8>, seq: usize) -> Result<(), WireFault> {
        out.extend_from_slice(br#"{"seq":"#);
        serde_json::to_writer(&mut *out, &seq).map_err(WireFault::Output)?;
        out.extend_from_slice(br#","event":{"#);
        let message_first = self.order.0 & 256 != 0;
        if !message_first {
            out.extend_from_slice(br#""kind":"user","#);
        }
        out.extend_from_slice(br#""message":{"#);
        for (i, field) in self.order.fields().enumerate() {
            if i != 0 {
                out.push(b',');
            }
            match field {
                0 => {
                    out.extend_from_slice(br#""id":"#);
                    serde_json::to_writer(&mut *out, self.id.as_ref()).map_err(WireFault::Output)?;
                }
                1 => out.extend_from_slice(br#""role":"user""#),
                2 => out.extend_from_slice(br#""source":{"kind":"user"}"#),
                _ => self.write_content(out)?,
            }
        }
        out.push(b'}');
        if message_first {
            out.extend_from_slice(br#","kind":"user""#);
        }
        out.extend_from_slice(br#"},"surfaceOp":"append"}"#);
        Ok(())
    }
    fn write_content(&self, out: &mut Vec<u8>) -> Result<(), WireFault> {
        let text_first = self.order.0 & 512 != 0;
        out.extend_from_slice(br#""content":[{"#);
        if !text_first {
            out.extend_from_slice(br#""type":"text","#);
        }
        out.extend_from_slice(br#""text":"#);
        serde_json::to_writer(&mut *out, &self.text).map_err(WireFault::Output)?;
        if text_first {
            out.extend_from_slice(br#","type":"text""#);
        }
        out.extend_from_slice(b"}]");
        Ok(())
    }
}
