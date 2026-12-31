//! The public log preserves caller key order. Capture it while reading the
//! typed fields. Open extension maps already preserve their relative order.
//! Intern layouts only within one admission batch, never across callers.
mod event;
mod extensions;
pub(super) use extensions::{Record, has_extensions, pruned};
mod json;
pub(in crate::run_engine) use json::Full;
mod message;
mod result;
mod row;
mod usage;

use super::{HistoryEvent, WireFault};
pub(super) use row::{HostWrite, Stored};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{Error, MapAccess, Visitor},
};
use std::{borrow::Cow, collections::HashSet, fmt, marker::PhantomData, sync::Arc};

pub(super) type Order = Option<Arc<Shape>>;

#[derive(Default)]
pub(super) struct Shapes(HashSet<Arc<Shape>>);

#[derive(Default, Eq, PartialEq, Hash)]
pub(super) struct Shape {
    extra: Option<Box<extensions::Extensions>>,
    envelope: Vec<row::Field>,
    event: event::Layout,
    replacement: Vec<row::ReplacementField>,
}

impl Shapes {
    pub(super) fn intern(&mut self, shape: Shape) -> Order {
        // Extension payloads are specific to a single row, never a layout cache key.
        if shape.extra.is_some() {
            return Some(Arc::new(shape));
        }
        if let Some(shape) = self.0.get(&shape) {
            return Some(shape.clone());
        }
        let shape = Arc::new(shape);
        self.0.insert(shape.clone());
        Some(shape)
    }

    pub(super) fn promoted(&mut self, packet: &str) -> Result<(HistoryEvent, Order), WireFault> {
        #[derive(Deserialize)]
        struct Admitted {
            event: Captured<HistoryEvent>,
        }
        // Compact admission already checked sequence and append operation.
        let Admitted { event } = serde_json::from_str(packet).map_err(WireFault::Input)?;
        let order = self.intern(Shape {
            event: event.keys,
            ..Shape::default()
        });
        Ok((event.value, order))
    }
}

#[derive(Deserialize)]
struct Name<'a>(#[serde(borrow)] Cow<'a, str>);

trait Fields: Sized {
    type Keys;
    fn read<'de, A: MapAccess<'de>>(map: A) -> Result<Captured<Self>, A::Error>;
    fn write<S: Serializer>(&self, keys: &Self::Keys, out: S) -> Result<S::Ok, S::Error>;
}

struct Captured<T: Fields> {
    value: T,
    keys: T::Keys,
}

struct Read<T>(PhantomData<T>);
impl<'de, T: Fields> Visitor<'de> for Read<T> {
    type Value = Captured<T>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a history object")
    }
    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::read(map)
    }
}

impl<'de, T: Fields> Deserialize<'de> for Captured<T> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_map(Read(PhantomData))
    }
}

struct Ordered<'a, T: Fields>(&'a T, &'a T::Keys);
impl<T: Fields> Serialize for Ordered<'_, T> {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        self.0.write(self.1, out)
    }
}

fn required<T, E: Error>(input: Option<T>, key: &'static str) -> Result<T, E> {
    input.ok_or_else(|| E::missing_field(key))
}

impl<T: Fields> Captured<T> {
    fn optional(item: Option<Self>, keys: &mut T::Keys) -> Option<T> {
        item.map(|item| {
            *keys = item.keys;
            item.value
        })
    }
}

fn unique<E: Error>(duplicate: bool) -> Result<(), E> {
    if duplicate {
        Err(E::custom("duplicate history field"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;

// createUserMessage appends role and id after the checkpoint source and content.
pub(super) fn checkpoint() -> Order {
    use row::ReplacementField::{From, Op, Targets, To};
    let mut shape = Shape::text(false, false, 2, 1);
    shape.replacement = vec![Op, From, To, Targets];
    Some(Arc::new(shape))
}
