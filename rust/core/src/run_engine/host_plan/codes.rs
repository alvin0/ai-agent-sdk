//! Session binding code points and input masks. No policy is encoded here.
macro_rules! codes {
    ($name:ident { $($key:ident: $value:literal),+ $(,)? }) => {
        #[cfg(feature = "js-glue")]
        pub(crate) struct $name;
        #[cfg(feature = "js-glue")]
        impl $name {
            $(pub(crate) const $key: f64 = $value;)+
        }
    };
}

macro_rules! facts {
    ($($entry:tt)*) => {
        #[cfg(feature = "js-glue")]
        host!($($entry)*);
    };
}

macro_rules! host {
    ($name:ident { $($key:ident: $value:literal),+ $(,)? }) => {
        pub(crate) struct $name {
            $(pub(crate) $key: bool,)+
        }
        impl $name {
            pub(crate) fn from_bits(bits: u32) -> Self {
                Self { $($key: bits & $value != 0,)+ }
            }
        }
    };
}

macro_rules! flags {
    ($name:ident { $($key:ident: $value:literal),+ $(,)? }) => {
        pub(crate) struct $name;
        impl $name {
            $(pub(crate) const $key: u32 = $value;)+
        }
    };
}

include!("fields.rs");
session_fields!(codes, facts, flags, host);
