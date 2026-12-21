macro_rules! import_binding {
    (* as $name:ident) => {
        concat!("* as ", stringify!($name))
    };
    ($name:ident as $alias:ident) => {
        concat!(stringify!($name), " as ", stringify!($alias))
    };
    (type $name:ident as $alias:ident) => {
        concat!("type ", stringify!($name), " as ", stringify!($alias))
    };
    ($name:ident) => {
        stringify!($name)
    };
    (type $name:ident) => {
        concat!("type ", stringify!($name))
    };
}

macro_rules! import_head {
    (mixed_export) => {
        "export"
    };
    (type_only) => {
        "import type"
    };
    (mixed) => {
        "import"
    };
    (type_export) => {
        "export type"
    };
}

macro_rules! publish {
    (
        $emit:ident
        $(#[doc = $doc:literal])*
        imports [$($kind:ident [$([$($binding:tt)+]),+ $(,)?] from $path:literal;)*]
        items [$($name:ty),* $(,)?]
    ) => {
        pub fn $emit(out: &mut $crate::render::Module) {
            out.module_docs(&[$($doc),*]);
            $(out.import(import_head!($kind), &[$(import_binding!($($binding)+)),+], $path);)*
            out.line("");
            $(out.item::<$name>();)*
        }
    };
}

macro_rules! type_docs {
    ($name:ident, $($doc:literal),+ $(,)?) => {
        pub struct $name;
        impl $crate::types::TypeDocs for $name {
            const DOCS: $crate::render::Docs = &[$($doc),+];
        }
    };
}

macro_rules! rename_ref {
    ($name:ident = $target:ty;) => {
        named!($name);
    };
}

macro_rules! projected {
    ($name:ident = $native:ty as $surface:ty;) => {
        pub type $name = $surface;
    };
}

macro_rules! publish_exports {
    ($emit:ident named [$([$($binding:tt)+]),+ $(,)?] $(from $path:literal)?) => {
        pub fn $emit(out: &mut $crate::render::Module) {
            out.type_exports(&[$(import_binding!($($binding)+)),+], None $(.or(Some($path)))?);
        }
    };
    ($emit:ident star from $path:literal) => {
        pub fn $emit(out: &mut $crate::render::Module) {
            out.star($path);
        }
    };
    ($emit:ident bindings [$([$($binding:tt)+]),+ $(,)?]) => {
        pub fn $emit(out: &mut $crate::render::Module) {
            out.type_bindings(&[$(import_binding!($($binding)+)),+]);
        }
    };
}

macro_rules! literal_filters {
    ($($filter:tt)*) => {};
}
