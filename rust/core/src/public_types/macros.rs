macro_rules! native_host_record {
    ([$($docs:tt)*] $name:ident [[$param:ident] [HookEvent] [$default:ty]] {$($fields:tt)*}) => {
        $($docs)* pub struct $name<$param: HookEvent = $default> { $($fields)* }
    };
    ([$($docs:tt)*] $name:ident [] {$($fields:tt)*}) => {
        $($docs)* pub struct $name { $($fields)* }
    };
    ([$($docs:tt)*] $name:ident [$([$param:ident] [$($bound:ident)?] [$($default:ty)?])+] {$($fields:tt)*}) => {
        $($docs)* pub struct $name<$($param $(= $default)?),+> { $($fields)* }
    };
}

macro_rules! field_type {
    ($ty:ty) => { $ty };
    ($ty:ty, $optional:literal) => { Option<$ty> };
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
        record!(@native $kind
            [$(#[doc = $doc])*] $name [$([$param] [$($bound)?] [$($default)?])?]
            [$($($parent: $flat),+)?] [$($index: $index_ty)?]
            {$($(#[doc = $field_doc])* $field: $ty => $key $(, $optional)?;)*}
        );
    };
    (@native data [$(#[doc = $doc:literal])*] $name:ident [[$param:ident] [$($bound:ident)?] [$($default:ty)?]]
        [$($parent:ident : $flat:ty),*] [$($index:ident : $index_ty:ty)?]
        {$($fields:tt)*}
    ) => {
        generic_data_record! {
            [$(#[doc = $doc])*] $name [$param] [$($bound)?] [$($default)?]
            [$(#[serde(flatten)] pub $parent: $flat,)* $(#[serde(flatten)] pub $index: $index_ty,)?]
            $($fields)*
        }
    };
    (@native data [$(#[doc = $doc:literal])*] $name:ident []
        [$($parent:ident : $flat:ty),*] [$($index:ident : $index_ty:ty)?]
        {$($(#[doc = $field_doc:literal])* $field:ident : $ty:ty => $key:literal $(, $optional:literal)?;)*}
    ) => {
        $(#[doc = $doc])*
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct $name {
            $(#[serde(flatten)] pub $parent: $flat,)*
            $(#[serde(flatten)] pub $index: $index_ty,)?
            $(
                $(#[doc = $field_doc])*
                #[serde(rename = $key $(, default, deserialize_with = "crate::public_types::deserialize_present",
                    skip_serializing_if = $optional)?)]
                pub $field: field_type!($ty $(, $optional)?),
            )*
        }
    };
    (@native host [$(#[doc = $doc:literal])*] $name:ident [$([$param:ident] [$($bound:ident)?] [$($default:ty)?])*]
        [$($parent:ident : $flat:ty),*] [$($index:ident : $index_ty:ty)?]
        {$($(#[doc = $field_doc:literal])* $field:ident : $ty:ty => $key:literal $(, $optional:literal)?;)*}
    ) => {
        native_host_record! { [$(#[doc = $doc])*] $name [$([$param] [$($bound)?] [$($default)?])*] {
            $(pub $parent: $flat,)*
            $(pub $index: $index_ty,)?
            $($(#[doc = $field_doc])* pub $field: field_type!($ty $(, $optional)?),)*
        } }
    };
}

macro_rules! literals {
    ($(#[doc = $doc:literal])* $visibility:ident $projection:ident $name:ident {
        $($variant:ident => $value:literal),+ $(,)?
    }) => {
        $(#[doc = $doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
        pub enum $name {
            $(#[serde(rename = $value)] $variant),+
        }

        impl $crate::public_types::StringKeys for $name {
            const KEYS: &'static [&'static str] = &[$($value),+];
        }

        impl $crate::public_types::WireName for $name {
            fn wire_name(&self) -> &'static str {
                match self {
                    $(Self::$variant => $value),+
                }
            }
        }
    };
}

macro_rules! union {
    ($(#[doc = $doc:literal])* $visibility:ident $projection:ident $kind:ident $name:ident
        $(fallback [$other:ident($opaque:ty) as $typed:ty])?
        $(as $surface:ty)? {
        $($variant:ident($ty:ty)),+ $(,)?
    }) => {
        union!(@native $kind [$(#[doc = $doc])*] $name { $($variant($ty)),+ $(, $other($opaque))? });
    };
    (@native data [$(#[doc = $doc:literal])*] $name:ident { $($variant:ident($ty:ty)),+ }) => {
        $(#[doc = $doc])*
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(untagged)]
        pub enum $name {
            $($variant($ty)),+
        }
    };
    (@native host [$(#[doc = $doc:literal])*] $name:ident { $($variant:ident($ty:ty)),+ }) => {
        $(#[doc = $doc])*
        pub enum $name {
            $($variant($ty)),+
        }
    };
}

macro_rules! alias {
    ($(#[doc = $doc:literal])* $visibility:ident $name:ident
        $(<$param:ident $(: $bound:ident)? $(= $default:ty)?>)? = $ty:ty $(as $surface:ty)?;) => {
        $(#[doc = $doc])*
        pub type $name $(<$param $(= $default)?>)? = $ty;
    };
}

macro_rules! exception {
    ($(#[doc = $doc:literal])* $visibility:ident $name:ident = $native:ty;
        $construct:ident => $source:literal) => {
        $(#[doc = $doc])*
        pub type $name = $native;
    };
}

macro_rules! publish {
    ($($module:tt)*) => {};
}

macro_rules! symbols {
    ($($name:ident => $label:literal),* $(,)?) => {
        $(#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub struct $name;)*
    };
}

macro_rules! external {
    (migrated $name:ident => $native:ty) => {
        pub type $name = $native;
    };
    (object $name:ident => $tag:ident) => {
        pub type $name = Obj;
    };
    (json $name:ident => $tag:ident from $module:literal) => {
        pub type $name = JsonValue;
    };
    (data $name:ident => $tag:ident $(from $module:literal)?) => {
        pub type $name = DataRef<symbols::$tag>;
    };
    (host $name:ident => $tag:ident $(from $module:literal)?) => {
        pub type $name = JsRef<symbols::$tag>;
    };
    (brand $name:ident => $tag:ident) => {
        pub type $name = Brand<String, symbols::$tag>;
    };
    (data_generic $name:ident<$param:ident> => $tag:ident) => {
        pub type $name<$param> = DataRef<(symbols::$tag, $param)>;
    };
    (generic $name:ident<$param:ident> => $tag:ident $(from $module:literal)?) => {
        pub type $name<$param> = JsRef<(symbols::$tag, $param)>;
    };
}

macro_rules! type_docs {
    ($name:ident, $($doc:literal),+ $(,)?) => { $(#[doc = $doc])* pub struct $name; };
}

macro_rules! rename_ref {
    ($name:ident = $target:ty;) => {
        pub type $name = $target;
    };
}

macro_rules! generic_data_record {
    ($docs:tt $name:ident $param:tt $bound:tt $default:tt [$($out:tt)*]
        $(#[doc = $doc:literal])* $field:ident : $ty:ty => $key:literal, $optional:literal; $($remaining:tt)*
    ) => {
        generic_data_record! {
            $docs $name $param $bound $default
            [$($out)* $(#[doc = $doc])*
                #[serde(rename = $key, default, deserialize_with = "crate::public_types::deserialize_present",
                    skip_serializing_if = $optional)]
                pub $field: Option<$ty>,]
            $($remaining)*
        }
    };
    ($docs:tt $name:ident $param:tt $bound:tt $default:tt [$($out:tt)*]
        $(#[doc = $doc:literal])* $field:ident : $ty:ty => $key:literal; $($remaining:tt)*
    ) => {
        generic_data_record! {
            $docs $name $param $bound $default
            [$($out)* $(#[doc = $doc])* #[serde(rename = $key)] pub $field: $ty,]
            $($remaining)*
        }
    };
    ($docs:tt $name:ident [$param:ident] [String] $default:tt [$($fields:tt)*]) => {
        generic_data_record! { @struct $docs $name [$param: Ord] $default [$($fields)*] }
    };
    ($docs:tt $name:ident [$param:ident] [$($bound:ident)?] $default:tt [$($fields:tt)*]) => {
        generic_data_record! { @struct $docs $name [$param] $default [$($fields)*] }
    };
    (@struct [$($docs:tt)*] $name:ident [$param:ident $(: $bound:ident)?] [$($default:ty)?] [$($fields:tt)*]) => {
        $($docs)*
        #[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct $name<$param $(: $bound)? $(= $default)?> {
            $($fields)*
        }
    };
}

macro_rules! projected {
    ($name:ident = $native:ty as $surface:ty;) => {
        pub type $name = $native;
    };
}

macro_rules! publish_exports {
    ($($entry:tt)*) => {};
}

macro_rules! literal_filters {
    ($($name:ident $mode:ident prefix $prefix:literal $(, exact $extra:literal)?;)*) => {
        $(
            #[derive(Debug, Clone, Copy, PartialEq, Eq)]
            pub struct $name;

            impl $crate::public_types::StringFilter for $name {
                fn includes(value: &str) -> bool {
                    literal_filters!(@test $mode, value.starts_with($prefix) $(|| value == $extra)?)
                }
            }
        )*
    };
    (@test includes, $matches:expr) => { $matches };
    (@test excludes, $matches:expr) => { !($matches) };
}
