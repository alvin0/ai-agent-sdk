// One set of discriminants for the native and WASM enum and the generated catalog facade.
macro_rules! catalog_actions {
    ($emit:ident) => {
        $emit! { Refresh = 0, Good = 1, Latest = 2 }
    };
}

pub(crate) use catalog_actions;
