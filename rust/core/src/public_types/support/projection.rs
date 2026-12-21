use super::{DataRef, JsRef};
use core::marker::PhantomData;
use std::collections::{BTreeMap, BTreeSet};

pub type Group<T> = T;
pub type Inline<T> = T;
pub type Tuple<T, const READONLY: bool> = T;
pub type Partial<T> = DataRef<T>;
pub type Pick<T, K> = DataRef<(T, K)>;
pub type Required<T> = DataRef<T>;
pub type Map<K, V> = JsRef<BTreeMap<K, V>>;
pub type ReadonlyMap<K, V> = Map<K, V>;
pub type Set<T> = JsRef<BTreeSet<T>>;
pub type ReadonlySet<T> = Set<T>;
pub type Exclude<T, U> = DataRef<(T, U)>;
pub type NonNullable<T> = T;
pub type ReturnType<T> = T;
pub type Awaited<T> = T;
pub type Unconstrained = ();

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Never {}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(
    transparent,
    bound(serialize = "T: serde::Serialize", deserialize = "T: serde::Deserialize<'de>")
)]
pub struct TupleLabel<Name, T>(pub T, #[serde(skip)] PhantomData<Name>);

pub struct GenericFn<Name, Bound, A, R>(PhantomData<fn(Name, Bound, A) -> R>);
pub struct RestArg<Name, T>(PhantomData<(Name, T)>);
pub struct Constructor<A, R>(PhantomData<fn(A) -> R>);
pub struct Uint8Array<T>(PhantomData<T>);

pub type Bare<T, Name> = <(T, Name) as BareName>::Value;
pub trait BareName {
    type Value;
}
impl<T, Name> BareName for (T, Name) {
    type Value = T;
}

/// The absence of a JavaScript value. A JSON payload can represent it only as null.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Undefined;

pub type Parameter<Name> = JsRef<Name>;

pub type Defaulted<T> = T;
