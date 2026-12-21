macro_rules! publish_schema {
    ($($tokens:tt)*) => {};
}

macro_rules! schema_ref {
    (host $name:ident => $label:literal $(from $path:literal)? $(; $($param:ident),+)?) => {
        pub struct $name $(<$($param),+>)? $((core::marker::PhantomData<($($param,)+)>))?;
    };
    (data $name:ident [$tag:ident] => $label:literal $(from $path:literal)?) => {
        pub type $name = crate::public_types::DataRef<crate::public_types::symbols::$tag>;
    };
    (brand $name:ident [$tag:ident] => $label:literal) => {
        pub type $name = crate::public_types::Brand<String, crate::public_types::symbols::$tag>;
    };
}

macro_rules! query {
    ($name:ident = $native:ty => $value:literal) => {
        pub type $name = $native;
    };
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
        generic_record!(@native $kind
            [$(#[doc = $doc])*] $name [<$($parameter $(= $default)?),+>]
            [$($($parent: $flat),+)?]
            {$($(#[doc = $field_doc])* $field: $ty => $key $(, $optional)?;)*}
        );
    };
    (@native data [$(#[doc = $doc:literal])*] $name:ident [$($generics:tt)*]
        [$($parent:ident : $flat:ty),*]
        {$($(#[doc = $field_doc:literal])* $field:ident : $ty:ty => $key:literal $(, $optional:literal)?;)*}
    ) => {
        $(#[doc = $doc])*
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct $name $($generics)* {
            $(#[serde(flatten)] pub $parent: $flat,)*
            $(
                $(#[doc = $field_doc])*
                #[serde(rename = $key $(, default, deserialize_with = "crate::public_types::deserialize_present",
                    skip_serializing_if = $optional)?)]
                pub $field: $ty,
            )*
        }
    };
    (@native host [$($docs:tt)*] $name:ident [<$($param:ident $(= $default:ty)?),+>]
        [$($parents:tt)*] {$($fields:tt)*}
    ) => {
        record!(@native host [$($docs)*] $name [$([$param] [] [$($default)?])+]
            [$($parents)*] [] {$($fields)*});
    };
}

macro_rules! generic_alias {
    ($(#[doc = $doc:literal])* $visibility:ident $name:ident
        < $($parameter:ident ($tag:ident) [$($constraint:ty)?] [$($default:ty)?]),+ >
        = $ty:ty $(as $surface:ty)?;) => {
        $(#[doc = $doc])*
        pub type $name<$($parameter $(= $default)?),+> = $ty;
    };
}

macro_rules! inline_generic_record {
    ($kind:ident $name:ident < $($parameter:ident),+ > {
        $($(#[doc = $field_doc:literal])* $format:ident $field:ident : $ty:ty => $key:literal $(, $optional:literal)?;)*
    }) => {
        generic_record!(@native $kind
            [] $name [<$($parameter),+>] []
            {$($(#[doc = $field_doc])* $field: $ty => $key $(, $optional)?;)*}
        );
    };
}

macro_rules! projected_ref {
    ($name:ident => $label:literal $(from $path:literal)? = $native:ty) => {
        pub type $name = $native;
    };
}

macro_rules! brand_alias {
    ($(#[doc = $doc:literal])* $visibility:ident $name:ident => $key:literal, $value:literal) => {
        $(#[doc = $doc])*
        pub type $name = Brand<String, symbols::$name>;
    };
}

macro_rules! schema_outputs {
    ($($tokens:tt)*) => {};
}

macro_rules! native_use {
    ($($tokens:tt)*) => { use $($tokens)*; };
}

macro_rules! surface_use {
    ($($tokens:tt)*) => {};
}
