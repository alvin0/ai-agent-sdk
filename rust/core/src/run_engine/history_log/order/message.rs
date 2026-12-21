use super::{Captured, Fields, Name, Ordered, required};
use crate::model::{ContentBlock, ExtraFields, Message};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{MapAccess, SeqAccess, Visitor},
    ser::{SerializeMap, SerializeSeq},
};
use std::fmt;

// A block has only one fixed field. Its position is sufficient, even
// when extensions contain arbitrary nested objects.
impl Fields for ContentBlock {
    type Keys = usize;

    fn read<'de, A: MapAccess<'de>>(mut map: A) -> Result<Captured<Self>, A::Error> {
        let mut kind = None;
        let mut fields = ExtraFields::with_capacity(1);
        let mut keys = 0;
        while let Some(Name(name)) = map.next_key()? {
            if name == "type" {
                super::unique(kind.is_some())?;
                keys = fields.len();
                kind = Some(map.next_value()?);
            } else {
                fields.insert(name.into_owned(), map.next_value()?);
            }
        }
        Ok(Captured {
            value: Self {
                kind: required(kind, "type")?,
                fields,
            },
            keys,
        })
    }

    fn write<S: Serializer>(&self, position: &usize, out: S) -> Result<S::Ok, S::Error> {
        let mut map = out.serialize_map(Some(self.fields.len() + 1))?;
        let mut fields = self.fields.iter();
        for (key, value) in fields.by_ref().take(*position) {
            map.serialize_entry(key, value)?;
        }
        map.serialize_entry("type", &self.kind)?;
        for (key, value) in fields {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

// Most blocks put type first. Record only the exceptions.
pub(super) type Positions = Vec<(usize, usize)>;
#[derive(Default)]
pub(super) struct Blocks(pub Vec<ContentBlock>, pub Positions);
struct List;
impl<'de> Visitor<'de> for List {
    type Value = Blocks;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("content blocks")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Blocks, A::Error> {
        let mut blocks = Vec::with_capacity(1);
        let mut positions = Vec::new();
        while let Some(block) = seq.next_element::<Captured<ContentBlock>>()? {
            if block.keys != 0 {
                positions.push((blocks.len(), block.keys));
            }
            blocks.push(block.value);
        }
        Ok(Blocks(blocks, positions))
    }
}
impl<'de> Deserialize<'de> for Blocks {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_seq(List)
    }
}

pub(super) struct Content<'a>(pub &'a [ContentBlock], pub &'a Positions);
impl Serialize for Content<'_> {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        let mut list = out.serialize_seq(Some(self.0.len()))?;
        let mut positions = self.1.iter().peekable();
        for (index, block) in self.0.iter().enumerate() {
            let at = positions.next_if(|(i, _)| *i == index).map_or(0, |(_, at)| *at);
            list.serialize_element(&Ordered(block, &at))?;
        }
        list.end()
    }
}

#[derive(Default, Eq, PartialEq, Hash)]
pub(super) struct Layout {
    pub(super) role: usize,
    pub(super) content: usize,
    pub(super) blocks: Positions,
}

impl Fields for Message {
    type Keys = Layout;
    fn read<'de, A: MapAccess<'de>>(mut map: A) -> Result<Captured<Self>, A::Error> {
        let mut keys = Layout::default();
        let mut role = None;
        let mut content = None;
        let mut extra = ExtraFields::with_capacity(2);
        while let Some(Name(name)) = map.next_key()? {
            match name.as_ref() {
                "role" => {
                    super::unique(role.is_some())?;
                    keys.role = extra.len() + usize::from(content.is_some());
                    role = Some(map.next_value()?);
                }
                "content" => {
                    super::unique(content.is_some())?;
                    keys.content = extra.len() + usize::from(role.is_some());
                    let Blocks(items, positions) = map.next_value()?;
                    keys.blocks = positions;
                    content = Some(items);
                }
                _ => {
                    extra.insert(name.into_owned(), map.next_value()?);
                }
            }
        }
        Ok(Captured {
            value: Self {
                role: required(role, "role")?,
                content: required(content, "content")?,
                extra,
            },
            keys,
        })
    }

    fn write<S: Serializer>(&self, keys: &Layout, out: S) -> Result<S::Ok, S::Error> {
        let len = self.extra.len() + 2;
        let mut fields = out.serialize_map(Some(len))?;
        let mut extra = self.extra.iter();
        for i in 0..len {
            if i == keys.role {
                fields.serialize_entry("role", &self.role)?;
            } else if i == keys.content {
                fields.serialize_entry("content", &Content(&self.content, &keys.blocks))?;
            } else if let Some((key, value)) = extra.next() {
                fields.serialize_entry(key, value)?;
            }
        }
        fields.end()
    }
}
