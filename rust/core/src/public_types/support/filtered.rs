use core::marker::PhantomData;
use serde::{Deserialize, Deserializer, Serialize};

/// One of the string literals declared by a Rust enum.
pub trait WireName {
    fn wire_name(&self) -> &'static str;
}

/// The string predicate used to project a subset of an enum.
pub trait StringFilter {
    fn includes(value: &str) -> bool;
}

/// A member of a string enum whose wire name satisfies a declared predicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent, bound(serialize = "T: Serialize"))]
pub struct FilteredString<T, Filter> {
    value: T,
    #[serde(skip)]
    filter: PhantomData<fn() -> Filter>,
}

impl<T: WireName, Filter: StringFilter> FilteredString<T, Filter> {
    pub fn new(value: T) -> Result<Self, &'static str> {
        if Filter::includes(value.wire_name()) {
            Ok(Self {
                value,
                filter: PhantomData,
            })
        } else {
            Err("literal falls outside the declared subset")
        }
    }

    pub fn into_inner(self) -> T {
        self.value
    }
}

impl<'de, T, Filter> Deserialize<'de> for FilteredString<T, Filter>
where
    T: Deserialize<'de> + WireName,
    Filter: StringFilter,
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(T::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}
