macro_rules! schema_export {
    (item $out:ident $ty:ty) => { $out.item::<$ty>(); };
    (fields $out:ident $ty:ty) => { $out.fields::<$ty>(); };
    (section $out:ident) => { $out.section(); };
    (line_comment $out:ident $($doc:literal),+) => { $($out.line(concat!("// ", $doc));)+ };
    (comment $out:ident $($doc:literal),+) => { $out.module_docs(&[$($doc),+]); };
    (binding $out:ident [$($name:tt)+] $comma:literal) => {
        $out.line(concat!("  ", import_binding!($($name)+), $comma));
    };
    (link $out:ident $kind:ident [$([$($binding:tt)+]),*] $(from $path:literal)?) => {
        $out.link(import_head!($kind), &[$(import_binding!($($binding)+)),*], None $(.or(Some($path)))?);
    };
    (star $out:ident $path:literal) => { $out.star($path); };
    (unique $out:ident $name:ident) => { $out.line(concat!("declare const ", stringify!($name), ": unique symbol")); };
}

macro_rules! publish_schema {
    ($emit:ident { $($kind:ident ($($args:tt)*);)* }) => {
        pub fn $emit(out: &mut $crate::render::Module) {
            $(schema_export!($kind out $($args)*);)*
        }
    };
}

macro_rules! schema_ref {
    ($kind:ident $name:ident $([$tag:ident])? => $label:literal $(from $path:literal)? $(; $($param:ident),+)?) => {
        pub struct $name $(<$($param),+>)? $((core::marker::PhantomData<($($param,)+)>))?;
        impl $(<$($param: $crate::render::Ts),+>)? $crate::render::Ts for $name $(<$($param),+>)? {
            fn ts() -> $crate::render::Type {
                schema_ref!(@type $label, vec![$($($param::ts()),+)?] $(, $path)?)
            }
        }
    };
    (@type $label:expr, $args:expr, $path:literal) => {
        $crate::render::Type::Import($path, $label, $args)
    };
    (@type $label:expr, $args:expr) => {{
        let args: Vec<_> = $args;
        if args.is_empty() {
            $crate::render::Type::Name($label)
        } else {
            $crate::render::Type::Apply($label, args)
        }
    }};
}

macro_rules! query {
    ($name:ident = $native:ty => $value:literal) => {
        pub struct $name;
        impl $crate::render::Ts for $name {
            fn ts() -> $crate::render::Type {
                $crate::render::Type::Query($value)
            }
        }
    };
}

macro_rules! generic_marker {
    ($name:ident $(<$($parameter:ident $([$default:ty])?),+>)?) => {
        pub struct $name $(<$($parameter $(= $default)?),+> (core::marker::PhantomData<($($parameter,)+)>))?;
        impl $(<$($parameter: $crate::render::Ts),+>)? $crate::render::Ts for $name $(<$($parameter),+>)? {
            fn ts() -> $crate::render::Type {
                schema_ref!(@type stringify!($name), vec![$($($parameter::ts()),+)?])
            }
        }
    };
}

macro_rules! parameters {
    ($($parameter:ident $([$constraint:ty])? $([$default:ty])?),* $(,)?) => {
        vec![$($crate::render::Generic {
            name: stringify!($parameter),
            constraint: parameters!(@option $($constraint)?),
            default: parameters!(@option $($default)?),
        }),*]
    };
    (@option) => { None };
    (@option $ty:ty) => { Some(<$ty as $crate::render::Ts>::ts()) };
}

macro_rules! generic_record {
    ($(#[doc = $doc:literal])* $visibility:ident named $kind:ident $name:ident
        < $($parameter:ident ($tag:ident) [$($constraint:ty)?] [$($default:ty)?]),+ >
        $(extends [$($base:ty),+])?
        $(flatten [$($parent:ident : $flat:ty),+])?
        {
            $($(#[doc = $field_doc:literal])*
              $format:ident $field:ident : $ty:ty $(as $surface:ty)? => $key:literal $(, $optional:literal)?;)*
        }
    ) => {
        generic_marker!($name<$($parameter $([$default])?),+>);
        impl<$($parameter: $crate::render::Ts),+> $crate::render::RecordShape for $name<$($parameter),+> {
            fn members() -> Vec<$crate::render::Member> {
                vec![$($crate::render::Member {
                    format: format_of!($format),
                    name: $key,
                    optional: optional!($format $($optional)?),
                    ty: alias_surface!($ty $(, $surface)?),
                    docs: &[$($field_doc),*],
                }),*]
            }
        }
        impl $crate::render::Declaration for $name<$($crate::types::Parameter<symbols::$tag>),+> {
            fn declaration() -> $crate::render::Item {
                $crate::render::Item::Interface {
                    exported: visibility!($visibility),
                    name: stringify!($name),
                    docs: &[$($doc),*],
                    generic: vec![$($crate::render::Generic {
                        name: stringify!($parameter),
                        constraint: parameters!(@option $($constraint)?),
                        default: parameters!(@option $($default)?),
                    }),+],
                    bases: vec![$($(<$base as $crate::render::Ts>::ts()),+)?],
                    members: <Self as $crate::render::RecordShape>::members(),
                }
            }
        }
    };
}

macro_rules! generic_alias {
    ($(#[doc = $doc:literal])* $visibility:ident $name:ident
        < $($parameter:ident ($tag:ident) [$($constraint:ty)?] [$($default:ty)?]),+ >
        = $ty:ty $(as $surface:ty)?;) => {
        generic_marker!($name<$($parameter $([$default])?),+>);
        impl $crate::render::Declaration for $name<$($crate::types::Parameter<symbols::$tag>),+> {
            fn declaration() -> $crate::render::Item {
                $(type $parameter = $crate::types::Parameter<symbols::$tag>;)+
                $crate::render::Item::Alias {
                    exported: visibility!($visibility),
                    name: stringify!($name),
                    docs: &[$($doc),*],
                    generic: vec![$($crate::render::Generic {
                        name: stringify!($parameter),
                        constraint: parameters!(@option $($constraint)?),
                        default: parameters!(@option $($default)?),
                    }),+],
                    ty: alias_surface!($ty $(, $surface)?),
                }
            }
        }
    };
}

macro_rules! inline_generic_record {
    ($kind:ident $name:ident < $($parameter:ident),+ > {
        $($(#[doc = $field_doc:literal])* $format:ident $field:ident : $ty:ty => $key:literal $(, $optional:literal)?;)*
    }) => {
        generic_marker!($name<$($parameter),+>);
        impl<$($parameter: $crate::render::Ts),+> $crate::render::RecordShape for $name<$($parameter),+> {
            fn members() -> Vec<$crate::render::Member> {
                vec![$($crate::render::Member {
                    format: format_of!($format),
                    name: $key,
                    optional: optional!($format $($optional)?),
                    ty: <$ty as $crate::render::Ts>::ts(),
                    docs: &[$($field_doc),*],
                }),*]
            }
        }
    };
}

macro_rules! projected_ref {
    ($name:ident => $label:literal $(from $path:literal)? = $native:ty) => {
        schema_ref!(host $name => $label $(from $path)?);
    };
}

macro_rules! brand_alias {
    ($(#[doc = $doc:literal])* $visibility:ident $name:ident => $key:literal, $value:literal) => {
        named!($name);
        impl $crate::render::Declaration for $name {
            fn declaration() -> $crate::render::Item {
                use $crate::render::{Item, Member, MemberFormat, Type, literal};
                Item::Alias {
                    exported: visibility!($visibility),
                    name: stringify!($name),
                    docs: &[$($doc),*],
                    generic: vec![],
                    ty: Type::Intersection(vec![
                        Type::Name("string"),
                        Type::Object(vec![Member {
                            name: $key,
                            format: MemberFormat::ComputedReadonly,
                            optional: false,
                            ty: literal($value),
                            docs: &[],
                        }]),
                    ]),
                }
            }
        }
    };
}

macro_rules! schema_outputs {
    ($($mode:tt $path:literal => $emit:path;)*) => {
        pub(crate) const OUTPUTS: &[(&str, crate::Output)] = &[
            $(($path, schema_outputs!(@mode $mode $emit))),*
        ];
    };
    (@mode "file" $emit:path) => { crate::Output::Module($emit) };
    (@mode "section" $emit:path) => { crate::Output::Sections(&[$emit]) };
}

macro_rules! native_use {
    ($($tokens:tt)*) => {};
}

macro_rules! surface_use {
    ($($tokens:tt)*) => { use $($tokens)*; };
}
