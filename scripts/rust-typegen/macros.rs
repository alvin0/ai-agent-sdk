macro_rules! visibility {
    (exported) => {
        true
    };
    (internal) => {
        false
    };
}

macro_rules! format_of {
    (required_readonly) => {
        $crate::render::MemberFormat::Readonly
    };
    (required_mutable) => {
        $crate::render::MemberFormat::Mutable
    };
    (readonly) => {
        $crate::render::MemberFormat::Readonly
    };
    (mutable) => {
        $crate::render::MemberFormat::Mutable
    };
    (quoted) => {
        $crate::render::MemberFormat::Quoted
    };
    (private_readonly) => {
        $crate::render::MemberFormat::PrivateReadonly
    };
    (index) => {
        $crate::render::MemberFormat::Index
    };
    (readonly_index) => {
        $crate::render::MemberFormat::ReadonlyIndex
    };
    (first_readonly_index) => {
        $crate::render::MemberFormat::FirstReadonlyIndex
    };
    (call) => {
        $crate::render::MemberFormat::Call
    };
    (readonly_quoted) => {
        $crate::render::MemberFormat::ReadonlyQuoted
    };
    (method) => {
        $crate::render::MemberFormat::Method
    };
}

macro_rules! optional {
    (required_readonly $($tail:tt)*) => {
        false
    };
    (required_mutable $($tail:tt)*) => {
        false
    };
    ($format:ident $predicate:literal, required) => {
        false
    };
    ($format:ident) => {
        false
    };
    ($format:ident $predicate:literal) => {
        true
    };
}

macro_rules! named {
    ($name:ident) => {
        pub struct $name;
        impl $crate::render::Ts for $name {
            fn ts() -> $crate::render::Type {
                $crate::render::Type::Name(stringify!($name))
            }
        }
    };
    ($name:ident, $param:ident $(= $default:ty)?) => {
        pub struct $name<$param $(= $default)?>(core::marker::PhantomData<$param>);
        impl<$param: $crate::render::Ts> $crate::render::Ts for $name<$param> {
            fn ts() -> $crate::render::Type {
                $crate::render::Type::Apply(stringify!($name), vec![$param::ts()])
            }
        }
    };
}

macro_rules! generic {
    () => { vec![] };
    ($param:ident $(: $bound:ident)? $(= $default:ty)?) => {
        vec![$crate::render::Generic {
            name: stringify!($param),
            constraint: None $(.or(Some(<$bound as $crate::render::Ts>::ts())))?,
            default: None $(.or(Some(<$default as $crate::render::Ts>::ts())))?,
        }]
    };
}

macro_rules! record {
    ($(#[doc = $doc:literal])* $visibility:ident $projection:ident $kind:ident $name:ident
        $(<$param:ident $(: $bound:ident)? $(= $default:ty)?>)?
        $(extends [$($base:ty),+])?
        $(flatten [$($parent:ident : $flat:ty),+])?
        $(index [$index:ident : $index_ty:ty => $index_format:ident])?
        {
            $($(#[doc = $field_doc:literal])*
              $format:ident $field:ident : $ty:ty $(as $surface:ty)?
                  => $key:literal $(, $optional:literal $(, $required:ident)?)?;)*
        }
    ) => {
        record!(@marker $projection $name $(, $param $(= $default)?)?);
        impl $(<$param: $crate::render::Ts>)? $crate::render::RecordShape for $name $(<$param>)? {
            fn members() -> Vec<$crate::render::Member> {
                $(type $param = $crate::types::Parameter<symbols::$param>;)?
                let members = vec![$($crate::render::Member {
                    format: format_of!($format),
                    name: $key,
                    optional: optional!($format $($optional $(, $required)?)?),
                    ty: alias_surface!($ty $(, $surface)?),
                    docs: &[$($field_doc),*],
                },)* $($crate::render::Member {
                    format: format_of!($index_format),
                    name: "",
                    optional: false,
                    ty: <$index_ty as $crate::render::Ts>::ts(),
                    docs: &[],
                },)?];
                $crate::render::order_index(members)
            }
        }
        impl $(<$param: $crate::render::Ts>)? $crate::render::Declaration for $name $(<$param>)? {
            fn declaration() -> $crate::render::Item {
                $(
                    type $param = $crate::types::Parameter<symbols::$param>;
                    let _ = core::marker::PhantomData::<$param>;
                )?
                $crate::render::Item::Interface {
                    exported: visibility!($visibility),
                    name: stringify!($name),
                    docs: &[$($doc),*],
                    generic: generic!($($param $(: $bound)? $(= $default)?)?),
                    bases: vec![$($(<$base as $crate::render::Ts>::ts()),+)?],
                    members: <Self as $crate::render::RecordShape>::members(),
                }
            }
        }
    };
    (@marker named $name:ident $(, $param:ident $(= $default:ty)?)?) => {
        named!($name $(, $param $(= $default)?)?);
    };
    (@marker inline $name:ident $(, $param:ident $(= $default:ty)?)?) => {
        pub struct $name $(<$param $(= $default)?> (core::marker::PhantomData<$param>))?;
        impl $(<$param: $crate::render::Ts>)? $crate::render::Ts for $name $(<$param>)? {
            fn ts() -> $crate::render::Type {
                $crate::render::Type::Object(<Self as $crate::render::RecordShape>::members())
            }
        }
    };
}

macro_rules! literals {
    ($(#[doc = $doc:literal])* $visibility:ident $projection:ident $name:ident {
        $($variant:ident => $value:literal),+ $(,)?
    }) => {
        literals!(@marker $projection $name [$($value),+]);
        impl $crate::render::Declaration for $name {
            fn declaration() -> $crate::render::Item {
                $crate::render::Item::Alias {
                    exported: visibility!($visibility),
                    name: stringify!($name),
                    docs: &[$($doc),*],
                    generic: vec![],
                    ty: literals!(@ty $($value),+),
                }
            }
        }
    };
    (@marker named $name:ident [$($value:literal),+]) => { named!($name); };
    (@marker inline $name:ident [$($value:literal),+]) => {
        pub struct $name;
        impl $crate::render::Ts for $name {
            fn ts() -> $crate::render::Type { literals!(@ty $($value),+) }
        }
    };
    (@ty $value:literal) => { $crate::render::literal($value) };
    (@ty $($value:literal),+) => { $crate::render::Type::Union(vec![$($crate::render::literal($value)),+]) };
}

macro_rules! union {
    ($(#[doc = $doc:literal])* $visibility:ident $projection:ident $kind:ident $name:ident
        $(fallback [$other:ident($opaque:ty) as $typed:ty])?
        $(as $surface:ty)? {
        $($variant:ident($ty:ty)),+ $(,)?
    }) => {
        union!(@marker $projection $name [$([$surface])?] [$($typed,)? $($ty),+]);
        impl $crate::render::Declaration for $name {
            fn declaration() -> $crate::render::Item {
                $crate::render::Item::Alias {
                    exported: visibility!($visibility),
                    name: stringify!($name),
                    docs: &[$($doc),*],
                    generic: vec![],
                    ty: union!(@surface $([$surface])? [$($typed,)? $($ty),+]),
                }
            }
        }
    };
    (@marker named $name:ident [$([$surface:ty])?] [$($ty:ty),+]) => { named!($name); };
    (@marker inline $name:ident [$([$surface:ty])?] [$($ty:ty),+]) => {
        pub struct $name;
        impl $crate::render::Ts for $name {
            fn ts() -> $crate::render::Type { union!(@surface $([$surface])? [$($ty),+]) }
        }
    };
    (@surface [$surface:ty] [$($ty:ty),+]) => { <$surface as $crate::render::Ts>::ts() };
    (@surface [$($ty:ty),+]) => { $crate::render::Type::Union(vec![$(<$ty as $crate::render::Ts>::ts()),+]) };
}

macro_rules! alias_surface {
    ($ty:ty) => {
        <$ty as $crate::render::Ts>::ts()
    };
    ($ty:ty, $surface:ty) => {
        <$surface as $crate::render::Ts>::ts()
    };
}

macro_rules! alias {
    ($(#[doc = $doc:literal])* $visibility:ident $name:ident
        $(<$param:ident $(: $bound:ident)? $(= $default:ty)?>)? = $ty:ty $(as $surface:ty)?;) => {
        named!($name $(, $param $(= $default)?)?);
        impl $(<$param: $crate::render::Ts>)? $crate::render::Declaration for $name $(<$param>)? {
            fn declaration() -> $crate::render::Item {
                $(type $param = $crate::types::Parameter<symbols::$param>;)?
                $crate::render::Item::Alias {
                    exported: visibility!($visibility),
                    name: stringify!($name),
                    docs: &[$($doc),*],
                    generic: generic!($($param $(: $bound)? $(= $default)?)?),
                    ty: alias_surface!($ty $(, $surface)?),
                }
            }
        }
    };
}

macro_rules! allowed {
    (value_index HookEventName) => {};
    (mapped HooksConfig) => {};
    (mapped ScopedWorkerSessionOptions) => {};
    (conditional PublicContentEvent) => {};
}

macro_rules! exception {
    ($(#[doc = $doc:literal])* $visibility:ident $name:ident = $native:ty;
        $construct:ident => $source:literal) => {
        allowed!($construct $name);
        named!($name);
        impl $crate::render::Declaration for $name {
            fn declaration() -> $crate::render::Item {
                $crate::render::Item::Alias {
                    exported: visibility!($visibility),
                    name: stringify!($name),
                    docs: &[$($doc),*],
                    generic: vec![],
                    ty: $crate::render::Type::Escape($source),
                }
            }
        }
    };
}

macro_rules! symbols {
    ($($name:ident => $label:literal),* $(,)?) => {
        $(pub struct $name;
          impl $crate::types::Symbol for $name {
              const NAME: &'static str = $label;
          })*
    };
}

macro_rules! external {
    (migrated $name:ident => $native:ty) => { named!($name); };
    ($kind:ident $name:ident => $tag:ident) => {
        pub struct $name;
        impl $crate::render::Ts for $name {
            fn ts() -> $crate::render::Type {
                $crate::render::Type::Name(<symbols::$tag as $crate::types::Symbol>::NAME)
            }
        }
    };
    ($kind:ident $name:ident => $tag:ident from $module:literal) => {
        pub struct $name;
        impl $crate::render::Ts for $name {
            fn ts() -> $crate::render::Type {
                $crate::render::Type::Import($module, <symbols::$tag as $crate::types::Symbol>::NAME, Vec::new())
            }
        }
    };
    (data_generic $name:ident<$param:ident> => $tag:ident) => {
        external!(generic $name<$param> => $tag);
    };
    (generic $name:ident<$param:ident> => $tag:ident $(from $module:literal)?) => {
        pub struct $name<$param>(core::marker::PhantomData<$param>);
        impl<$param: $crate::render::Ts> $crate::render::Ts for $name<$param> {
            fn ts() -> $crate::render::Type {
                external!(@apply $tag, vec![$param::ts()] $(, $module)?)
            }
        }
    };
    (@apply $tag:ident, $params:expr) => {
        $crate::render::Type::Apply(<symbols::$tag as $crate::types::Symbol>::NAME, $params)
    };
    (@apply $tag:ident, $params:expr, $module:literal) => {
        $crate::render::Type::Import($module, <symbols::$tag as $crate::types::Symbol>::NAME, $params)
    };
}

include!("macros/publish.rs");
