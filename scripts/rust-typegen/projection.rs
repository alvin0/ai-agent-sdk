use crate::render::{Argument, Generic, MappedAccess, RecordShape, Syntax, Ts, Type};
use crate::types::{Param, Params, Symbol};
use core::marker::PhantomData;

macro_rules! applied {
    ($($type:ident<$($arg:ident),+>),+ $(,)?) => {$(
        pub struct $type<$($arg),+>(PhantomData<fn() -> ($($arg,)+)>);
        impl<$($arg: Ts),+> Ts for $type<$($arg),+> {
            fn ts() -> Type {
                Type::Apply(stringify!($type), vec![$($arg::ts()),+])
            }
        }
    )+};
}

applied! {
    Pick<T, K>, ReturnType<T>, NonNullable<T>, Awaited<T>, Required<T>,
    Map<K, V>, ReadonlyMap<K, V>, Set<T>, ReadonlySet<T>, Exclude<T, U>, Uint8Array<T>,
}

pub struct Never;
impl Ts for Never {
    fn ts() -> Type {
        Type::Name("never")
    }
}

pub struct Tuple<Elements, const READONLY: bool>(PhantomData<Elements>);
pub trait Elements {
    fn elements() -> Vec<Type>;
}
macro_rules! tuples {
    ($($($arg:ident),+);+ $(;)?) => {$(
        impl<$($arg: Ts),+> Elements for ($($arg,)+) {
            fn elements() -> Vec<Type> { vec![$($arg::ts()),+] }
        }
    )+};
}
tuples! { A; A, B; A, B, C; A, B, C, D; }

impl<T: Elements, const READONLY: bool> Ts for Tuple<T, READONLY> {
    fn ts() -> Type {
        Type::Syntax(Syntax::Tuple(T::elements(), READONLY))
    }
}

pub struct TupleLabel<Name, T>(PhantomData<(Name, T)>);
impl<Name: Symbol, T: Ts> Ts for TupleLabel<Name, T> {
    fn ts() -> Type {
        Type::Syntax(Syntax::TupleLabel(Name::NAME, Box::new(T::ts())))
    }
}

pub struct Group<T>(PhantomData<T>);
impl<T: Ts> Ts for Group<T> {
    fn ts() -> Type {
        Type::Syntax(Syntax::Group(Box::new(T::ts())))
    }
}

pub struct Inline<T>(PhantomData<T>);
impl<T: RecordShape> Ts for Inline<T> {
    fn ts() -> Type {
        Type::Object(T::members())
    }
}

pub struct Constructor<A, R>(PhantomData<fn(A) -> R>);
impl<A: Params, R: Ts> Ts for Constructor<A, R> {
    fn ts() -> Type {
        Type::Syntax(Syntax::Constructor(A::arguments(), Box::new(R::ts())))
    }
}

pub struct RestArg<Name, T>(PhantomData<(Name, T)>);
impl<Name: Symbol, T: Ts> Param for RestArg<Name, T> {
    fn argument() -> Argument {
        Argument {
            name: Name::NAME,
            optional: false,
            rest: true,
            ty: T::ts(),
        }
    }
}

pub struct Unconstrained;
pub trait Constraint {
    fn bound() -> Option<Type>;
}
impl Constraint for Unconstrained {
    fn bound() -> Option<Type> {
        None
    }
}
impl<T: Ts> Constraint for T {
    fn bound() -> Option<Type> {
        Some(T::ts())
    }
}

pub struct GenericFn<Name, Bound, A, R>(PhantomData<fn(Name, Bound, A) -> R>);
impl<Name: Symbol, Bound: Constraint, A: Params, R: Ts> Ts for GenericFn<Name, Bound, A, R> {
    fn ts() -> Type {
        let param = Generic {
            name: Name::NAME,
            constraint: Bound::bound(),
            default: None,
        };
        Type::Syntax(Syntax::GenericCallback(
            vec![param],
            A::arguments(),
            Box::new(R::ts()),
        ))
    }
}

pub struct Mapped<Name, Source, Value, const READONLY: bool>(PhantomData<(Name, Source, Value)>);
impl<Name: Symbol, Source: Ts, Value: Ts, const READONLY: bool> Ts
    for Mapped<Name, Source, Value, READONLY>
{
    fn ts() -> Type {
        let access = if READONLY {
            MappedAccess::Readonly
        } else {
            MappedAccess::Mutable
        };
        Type::Syntax(Syntax::Mapped {
            access,
            key: Name::NAME,
            source: Box::new(Source::ts()),
            value: Box::new(Value::ts()),
        })
    }
}

pub struct Bare<T, Name>(PhantomData<(T, Name)>);
impl<T, Name: Symbol> Ts for Bare<T, Name> {
    fn ts() -> Type {
        Type::Name(Name::NAME)
    }
}

pub struct Defaulted<T>(PhantomData<T>);
impl<T: Ts> Ts for Defaulted<T> {
    fn ts() -> Type {
        Type::Defaulted
    }
}
