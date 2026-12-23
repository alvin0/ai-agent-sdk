//! Shared entry cache and JavaScript value types used by the binding trait.

use super::{Js, JsResult};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    hash::{BuildHasherDefault, Hasher},
};

/// A private name and the address of a noncapturing function. The compiled
/// functions bound the number of keys.
pub type SharedKey = (&'static str, usize);

/// Hashes short private names and addresses. It has no secret seed, so use it
/// only for tables with a bounded number of entries.
#[derive(Clone, Copy, Default)]
pub struct KeyHasher(u64);

impl KeyHasher {
    const fn mix(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for KeyHasher {
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for word in words {
            self.mix(u64::from_be_bytes(*word));
        }
        self.mix(rest.iter().fold(0, |word, byte| (word << 8) | u64::from(*byte)));
    }
    fn write_u8(&mut self, value: u8) {
        self.mix(u64::from(value));
    }
    fn write_usize(&mut self, value: usize) {
        self.mix(value as u64);
    }
    fn finish(&self) -> u64 {
        // The product's high bits are the mixed ones. Tables index by the low bits.
        self.0.rotate_left(26)
    }
}

pub type KeyMap<K, V> = HashMap<K, V, BuildHasherDefault<KeyHasher>>;

/// The longest name that a name table or a name cache keeps.
const NAME_BITS: u32 = 6;

/// A number that only this name has: its position in the image and its length.
/// None for a name that is long or that isn't in the 32 MiB after the base.
#[must_use]
pub fn name_code(name: &'static str, base: usize) -> Option<u32> {
    let position = u32::try_from((name.as_ptr() as usize).wrapping_sub(base)).ok()?;
    let length = u32::try_from(name.len()).ok()?;
    let fits = position >> (u32::BITS - 1 - NAME_BITS) == 0 && length >> NAME_BITS == 0;
    (fits && length > 0).then_some(position << NAME_BITS | length)
}

const TABLE_BITS: u32 = 12;
const PROBES: usize = 8;

/// Values of static names. Each entry is small and holds its own key, so a
/// lookup reads one cache line. A name that finds no free entry isn't kept.
pub struct NameTable<V>(Box<[Cell<(u32, V)>]>);

impl<V: Copy + Default> Default for NameTable<V> {
    fn default() -> Self {
        Self(vec![Cell::default(); 1 << TABLE_BITS].into())
    }
}

impl<V: Copy> NameTable<V> {
    fn find(&self, code: u32) -> Option<&Cell<(u32, V)>> {
        let start = Self::slot(code);
        (start..start + PROBES)
            .filter_map(|index| self.0.get(index % (1 << TABLE_BITS)))
            .find(|entry| [0, code].contains(&entry.get().0))
    }

    #[inline]
    pub fn get(&self, code: u32) -> Option<V> {
        let (tag, value) = self.0.get(Self::slot(code))?.get();
        if tag == code { Some(value) } else { self.probe(code) }
    }

    #[cold]
    fn probe(&self, code: u32) -> Option<V> {
        let (tag, value) = self.find(code)?.get();
        (tag == code).then_some(value)
    }

    const fn slot(code: u32) -> usize {
        (code.wrapping_mul(0x9e37_79b1) >> (u32::BITS - TABLE_BITS)) as usize
    }

    pub fn insert(&self, code: u32, value: V) {
        if let Some(entry) = self.find(code) {
            entry.set((code, value));
        }
    }
}

pub struct EntryCache<V>(RefCell<KeyMap<SharedKey, V>>);

impl<V> Default for EntryCache<V> {
    fn default() -> Self {
        Self(Default::default())
    }
}

impl<V: Clone + 'static> EntryCache<V> {
    pub fn get<J: Js<Value = V>>(&self, key: SharedKey, build: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
        if let Some(value) = self.0.borrow().get(&key) {
            return Ok(value.clone());
        }
        let function = build()?;
        self.0.borrow_mut().insert(key, function.clone());
        Ok(function)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Undefined,
    Null,
    Boolean,
    Number,
    String,
    Object,
    Function,
    Other,
}
