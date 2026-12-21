use super::{Captured, Fields, Name};
use crate::model::UsageCounters;
use serde::{Serializer, de::MapAccess, ser::SerializeMap};

#[derive(Eq, PartialEq, Hash)]
pub(super) enum Counter {
    Input,
    Output,
    Total,
    Read,
    Write,
    Reasoning,
    Extra,
}

impl Fields for UsageCounters {
    type Keys = Vec<Counter>;

    fn read<'de, A: MapAccess<'de>>(mut map: A) -> Result<Captured<Self>, A::Error> {
        use Counter::*;
        let mut keys = Vec::with_capacity(2);
        let mut value = Self::default();
        while let Some(Name(key)) = map.next_key()? {
            let item = map.next_value()?;
            let field = match key.as_ref() {
                "inputTokens" => {
                    value.input_tokens = Some(item);
                    Input
                }
                "outputTokens" => {
                    value.output_tokens = Some(item);
                    Output
                }
                "totalTokens" => {
                    value.total_tokens = Some(item);
                    Total
                }
                "cacheReadTokens" => {
                    value.cache_read_tokens = Some(item);
                    Read
                }
                "cacheWriteTokens" => {
                    value.cache_write_tokens = Some(item);
                    Write
                }
                "reasoningTokens" => {
                    value.reasoning_tokens = Some(item);
                    Reasoning
                }
                _ => {
                    value.extra.insert(key.into_owned(), item);
                    Extra
                }
            };
            super::unique(field != Extra && keys.contains(&field))?;
            keys.push(field);
        }
        Ok(Captured { value, keys })
    }

    fn write<S: Serializer>(&self, keys: &Self::Keys, out: S) -> Result<S::Ok, S::Error> {
        use Counter::*;
        let mut map = out.serialize_map(Some(keys.len()))?;
        let mut extra = self.extra.iter();
        for key in keys {
            match key {
                Input => map.serialize_entry("inputTokens", &self.input_tokens)?,
                Output => map.serialize_entry("outputTokens", &self.output_tokens)?,
                Total => map.serialize_entry("totalTokens", &self.total_tokens)?,
                Read => map.serialize_entry("cacheReadTokens", &self.cache_read_tokens)?,
                Write => map.serialize_entry("cacheWriteTokens", &self.cache_write_tokens)?,
                Reasoning => map.serialize_entry("reasoningTokens", &self.reasoning_tokens)?,
                Extra => {
                    let (k, v) = extra
                        .next()
                        .ok_or_else(|| serde::ser::Error::custom("missing usage extension"))?;
                    map.serialize_entry(k, v)?;
                }
            }
        }
        map.end()
    }
}
