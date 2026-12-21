use core::marker::PhantomData;

mod filtered;
mod json;
mod projection;
pub use filtered::*;
pub use json::*;
pub use projection::*;

pub type Any = serde_json::Value;
pub type Unknown = serde_json::Value;
pub type JsonValue = serde_json::Value;
pub type Obj = std::collections::BTreeMap<String, JsonValue>;
pub type ReadonlyArray<T> = Vec<T>;
pub type Record<K, V> = std::collections::BTreeMap<K, V>;
pub type Null = ();
pub type Void = ();
pub type Readonly<T> = T;
pub type Extract<T, U> = DataRef<(T, U)>;

macro_rules! marker {
    ($($name:ident $(<$($arg:ident),+>)?);+ $(;)?) => {
        $(pub struct $name $(<$($arg),+>)? $( (PhantomData<fn() -> ($($arg,)+)>) )?;)+
    };
}

marker! {
    AbortController; AbortSignal; RegExp;
    JsRef<Tag>; Promise<T>; AsyncIterable<T>; JsFn<Args, Result>;
    Arg<Name, T>; OptArg<Name, T>;
    KeyOf<T>;
}

pub trait HookEvent {}
impl HookEvent for String {}

include!("symbols.rs");

pub type Paren<T> = T;
pub type WithoutTypeArguments<T> = T;
pub type Tuple1<T> = (T,);
pub type Tuple2<A, B> = (A, B);
pub type Array<T> = Vec<T>;
pub type IndexField<Name, K, V> = Witness<Record<K, V>, Name>;

marker! {
    AsyncGenerator<T>; ValueQuery<Name>; JsConstructor<Args, Result>;
}

pub type MaybeUndefined<T> = T;
