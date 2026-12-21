use core::marker::PhantomData;

use super::{Params, Symbol, Ts, Type};
use crate::render::Expression;

macro_rules! expression {
    ($name:ident<$($param:ident : $bound:ident),+> => $value:expr) => {
        pub struct $name<$($param),+>(PhantomData<fn() -> ($($param,)+)>);
        impl<$($param: $bound),+> Ts for $name<$($param),+> {
            fn ts() -> Type {
                Type::Expression(Box::new($value))
            }
        }
    };
}

expression!(Paren<T: Ts> => Expression::Parenthesized(T::ts()));
expression!(Tuple1<T: Ts> => Expression::Tuple(vec![T::ts()]));
expression!(Tuple2<A: Ts, B: Ts> => Expression::Tuple(vec![A::ts(), B::ts()]));
expression!(ValueQuery<Name: Symbol> => Expression::ValueQuery(Name::NAME));
expression!(TemplatePrefix<Prefix: Symbol, T: Ts> => Expression::TemplatePrefix(Prefix::NAME, T::ts()));
expression!(IndexField<Name: Symbol, Key: Ts, Value: Ts> =>
    Expression::IndexSignature(Name::NAME, Key::ts(), Value::ts()));
expression!(JsConstructor<Args: Params, Result: Ts> => Expression::Constructor(Args::arguments(), Result::ts()));
expression!(Infer<Name: Symbol> => Expression::Infer(Name::NAME));
expression!(Conditional<Check: Ts, Bound: Ts, Yes: Ts, No: Ts> =>
    Expression::Conditional(Check::ts(), Bound::ts(), Yes::ts(), No::ts()));
expression!(ReadonlyMapped<Name: Symbol, Keys: Ts, Value: Ts> =>
    Expression::ReadonlyMapped(Name::NAME, Keys::ts(), Value::ts()));

pub struct WithoutTypeArguments<T>(PhantomData<T>);
impl<T: Ts> Ts for WithoutTypeArguments<T> {
    fn ts() -> Type {
        match T::ts() {
            Type::Apply(name, _) => Type::Name(name),
            ty => ty,
        }
    }
}

pub trait TypeDocs {
    const DOCS: crate::render::Docs;
}

pub struct Documented<Comment, T>(PhantomData<(Comment, T)>);
impl<Comment: TypeDocs, T: Ts> Ts for Documented<Comment, T> {
    fn ts() -> Type {
        Type::Expression(Box::new(Expression::Documented(Comment::DOCS, T::ts())))
    }
}

pub struct MaybeUndefined<T>(PhantomData<T>);
impl<T: Ts> Ts for MaybeUndefined<T> {
    fn ts() -> Type {
        Type::Union(vec![T::ts(), super::Undefined::ts()])
    }
}
