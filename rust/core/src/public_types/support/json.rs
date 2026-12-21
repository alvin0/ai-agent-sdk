use core::marker::PhantomData;
use serde::de::{self, DeserializeOwned};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub fn deserialize_present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(de: D) -> Result<Option<T>, D::Error> {
    T::deserialize(de).map(Some)
}

/// An external JSON contract. The tag keeps distinct SDK contracts separate in Rust.
#[derive(Serialize, Deserialize)]
#[serde(transparent, bound = "")]
pub struct DataRef<Tag> {
    pub value: serde_json::Value,
    #[serde(skip)]
    tag: PhantomData<fn() -> Tag>,
}

impl<Tag> DataRef<Tag> {
    pub fn new(value: serde_json::Value) -> Self {
        Self {
            value,
            tag: PhantomData,
        }
    }
}

impl<Tag> Clone for DataRef<Tag> {
    fn clone(&self) -> Self {
        Self::new(self.value.clone())
    }
}

impl<Tag> PartialEq for DataRef<Tag> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<Tag> core::fmt::Debug for DataRef<Tag> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.value.fmt(formatter)
    }
}

/// A string identity with a distinct SDK brand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent, bound(serialize = "T: Serialize", deserialize = "T: Deserialize<'de>"))]
pub struct Brand<T, Tag> {
    pub value: T,
    #[serde(skip)]
    tag: PhantomData<fn() -> Tag>,
}

impl<T, Tag> Brand<T, Tag> {
    pub fn new(value: T) -> Self {
        Self {
            value,
            tag: PhantomData,
        }
    }
}

pub type Index<Source, Key> = DataRef<(Source, Key)>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Either<A, B> {
    Left(A),
    Right(B),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct And<Left, Right> {
    #[serde(flatten)]
    pub left: Left,
    #[serde(flatten)]
    pub right: Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct Int<const N: u64>;

impl<const N: u64> TryFrom<u64> for Int<N> {
    type Error = &'static str;

    fn try_from(value: u64) -> Result<Self, Self::Error> {
        if value == N {
            Ok(Self)
        } else {
            Err("incorrect fixed numeric value")
        }
    }
}

impl<const N: u64> From<Int<N>> for u64 {
    fn from(_: Int<N>) -> Self {
        N
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "bool", into = "bool")]
pub struct Bool<const B: bool>;

impl<const B: bool> TryFrom<bool> for Bool<B> {
    type Error = &'static str;

    fn try_from(value: bool) -> Result<Self, Self::Error> {
        if value == B {
            Ok(Self)
        } else {
            Err("incorrect fixed boolean value")
        }
    }
}

impl<const B: bool> From<Bool<B>> for bool {
    fn from(_: Bool<B>) -> Self {
        B
    }
}

pub trait StringKeys {
    const KEYS: &'static [&'static str];
}

/// A record with selected optional keys omitted from its JSON representation.
#[derive(Debug, Clone, PartialEq)]
pub struct Omit<T, Keys> {
    pub value: T,
    keys: PhantomData<fn() -> Keys>,
}

impl<T, Keys> Omit<T, Keys> {
    pub fn new(value: T) -> Self {
        Self {
            value,
            keys: PhantomData,
        }
    }
}

fn omit_keys<Keys: StringKeys>(value: &mut serde_json::Value) {
    if let Some(fields) = value.as_object_mut() {
        for key in Keys::KEYS {
            fields.remove(*key);
        }
    }
}

impl<T: Serialize, Keys: StringKeys> Serialize for Omit<T, Keys> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut value = serde_json::to_value(&self.value).map_err(serde::ser::Error::custom)?;
        omit_keys::<Keys>(&mut value);
        value.serialize(serializer)
    }
}

impl<'de, T: DeserializeOwned, Keys: StringKeys> Deserialize<'de> for Omit<T, Keys> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let mut value = serde_json::Value::deserialize(de)?;
        omit_keys::<Keys>(&mut value);
        serde_json::from_value(value).map(Self::new).map_err(de::Error::custom)
    }
}

/// A portable value carrying a type parameter used by the host contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent, bound(serialize = "T: Serialize", deserialize = "T: Deserialize<'de>"))]
pub struct Witness<T, Tag> {
    pub value: T,
    #[serde(skip)]
    tag: PhantomData<fn() -> Tag>,
}

impl<T, Tag> Witness<T, Tag> {
    pub fn new(value: T) -> Self {
        Self {
            value,
            tag: PhantomData,
        }
    }
}
