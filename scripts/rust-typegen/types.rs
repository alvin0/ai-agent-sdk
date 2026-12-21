use core::marker::PhantomData;

use crate::render::{Argument, Ts, Type};

macro_rules! builtin_names {
    ($($ty:ident => $name:literal),+ $(,)?) => {
        $(impl Ts for $ty {
            fn ts() -> Type { Type::Name($name) }
        })+
    };
}

pub struct Unknown;
pub struct JsonValue;
pub struct Any;
pub struct Obj;
pub struct Null;
pub struct Void;
pub struct Undefined;
pub struct AbortSignal;
pub struct AbortController;
pub struct RegExp;

builtin_names! {
    String => "string", bool => "boolean", f64 => "number",
    Any => "any", Unknown => "unknown", JsonValue => "JsonValue", Obj => "object",
    Null => "null", Void => "void", Undefined => "undefined", AbortSignal => "AbortSignal",
    AbortController => "AbortController", RegExp => "RegExp",
}

macro_rules! applied_types {
    ($($type:ident<$($arg:ident),+>),+ $(,)?) => {$(
        pub struct $type<$($arg),+>(PhantomData<fn() -> ($($arg,)+)>);
        impl<$($arg: Ts),+> Ts for $type<$($arg),+> {
            fn ts() -> Type {
                Type::Apply(stringify!($type), vec![$($arg::ts()),+])
            }
        }
    )+};
}

applied_types! {
    Promise<T>, AsyncIterable<T>, Omit<T, K>, Extract<T, K>, Partial<T>, Readonly<T>, Record<K, V>,
    AsyncGenerator<T>, Array<T>,
}

pub struct ReadonlyArray<T>(PhantomData<T>);
impl<T: Ts> Ts for ReadonlyArray<T> {
    fn ts() -> Type {
        Type::Array(Box::new(T::ts()), true)
    }
}

impl<T: Ts> Ts for Box<T> {
    fn ts() -> Type {
        T::ts()
    }
}

impl<T: Ts> Ts for Vec<T> {
    fn ts() -> Type {
        Type::Array(Box::new(T::ts()), false)
    }
}

pub struct KeyOf<T>(PhantomData<T>);
impl<T: Ts> Ts for KeyOf<T> {
    fn ts() -> Type {
        Type::KeyOf(Box::new(T::ts()))
    }
}

pub struct Index<T, K>(PhantomData<(T, K)>);
impl<T: Ts, K: Ts> Ts for Index<T, K> {
    fn ts() -> Type {
        Type::Indexed(Box::new(T::ts()), Box::new(K::ts()))
    }
}

pub struct Either<A, B>(PhantomData<(A, B)>);
impl<A: Ts, B: Ts> Ts for Either<A, B> {
    fn ts() -> Type {
        Type::Union(vec![A::ts(), B::ts()])
    }
}

pub struct And<A, B>(PhantomData<(A, B)>);
impl<A: Ts, B: Ts> Ts for And<A, B> {
    fn ts() -> Type {
        Type::Intersection(vec![A::ts(), B::ts()])
    }
}

pub struct Int<const N: u64>;
impl<const N: u64> Ts for Int<N> {
    fn ts() -> Type {
        Type::Literal(N.to_string())
    }
}

pub struct Bool<const B: bool>;
impl<const B: bool> Ts for Bool<B> {
    fn ts() -> Type {
        Type::Literal(B.to_string())
    }
}

pub struct HookEvent;
impl Ts for HookEvent {
    fn ts() -> Type {
        crate::HookEventName::ts()
    }
}

pub trait Symbol {
    const NAME: &'static str;
}

pub struct Parameter<Name>(PhantomData<Name>);
impl<Name: Symbol> Ts for Parameter<Name> {
    fn ts() -> Type {
        Type::Name(Name::NAME)
    }
}

pub struct JsFn<Args, Result>(PhantomData<fn(Args) -> Result>);
pub struct Arg<Name, T>(PhantomData<(Name, T)>);
pub struct OptArg<Name, T>(PhantomData<(Name, T)>);

pub trait Param {
    fn argument() -> Argument;
}

impl<Name: Symbol, T: Ts> Param for Arg<Name, T> {
    fn argument() -> Argument {
        Argument {
            name: Name::NAME,
            optional: false,
            rest: false,
            ty: T::ts(),
        }
    }
}

impl<Name: Symbol, T: Ts> Param for OptArg<Name, T> {
    fn argument() -> Argument {
        Argument {
            name: Name::NAME,
            optional: true,
            rest: false,
            ty: T::ts(),
        }
    }
}

pub trait Params {
    fn arguments() -> Vec<Argument>;
}

impl Params for () {
    fn arguments() -> Vec<Argument> {
        Vec::new()
    }
}

macro_rules! tuples {
    ($($($arg:ident),+);+ $(;)?) => {$(
        impl<$($arg: Param),+> Params for ($($arg,)+) {
            fn arguments() -> Vec<Argument> { vec![$($arg::argument()),+] }
        }
    )+};
}
tuples! { A; A, B; A, B, C; A, B, C, D; A, B, C, D, E; }

impl<A: Params, T: Ts> Ts for JsFn<A, T> {
    fn ts() -> Type {
        Type::Callback(A::arguments(), Box::new(T::ts()))
    }
}

include!("../../rust/core/src/public_types/support/symbols.rs");

#[path = "expression_types.rs"]
mod expression_types;
pub use expression_types::*;
