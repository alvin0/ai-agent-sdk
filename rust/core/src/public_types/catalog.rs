// A merge-extensible TypeScript catalog and its portable closed Rust vocabulary.
macro_rules! data_catalog {
    (
        $(#[doc = $map_doc:literal])* map $map:ident;
        $(#[doc = $keys_doc:literal])* keys $keys:ident = $keys_native:ident;
        $(#[doc = $union_doc:literal])* union $union:ident;
        $($variant:ident ($field:ident: $ty:ty) => $key:literal),+ $(,)?
    ) => {
        record! {
            $(#[doc = $map_doc])*
            exported named data $map {
                $(quoted $field: $ty => $key;)*
            }
        }
        literals! {
            internal inline $keys_native { $($variant => $key),+ }
        }
        alias! {
            $(#[doc = $keys_doc])*
            exported $keys = $keys_native as KeyOf<$map>;
        }
        union! {
            $(#[doc = $union_doc])*
            exported named data $union as Index<$map, $keys> {
                $($variant($ty)),+
            }
        }
    };
}
