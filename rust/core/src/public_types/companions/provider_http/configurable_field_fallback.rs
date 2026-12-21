use super::super::super::*;

record! {
    exported named host FieldFallbackOptions {
        #[doc = "Tests one dispatch failure to decide whether the optional field caused"]
        #[doc = "it. Consulted only up to the first `true`: once the fallback trips, this"]
        #[doc = "adapter instance never tries the field again, so a persistently failing"]
        #[doc = "route costs one extra round trip total, not one per call."]
        readonly is_field_rejection: JsFn<(Arg<symbols::Error, Unknown>,), bool> => "isFieldRejection";
    }
}

publish! {
    emit_0
    imports []
    items [
        FieldFallbackOptions,
    ]
}

pub mod symbols {
    symbols! {
        Error => "error",
    }
}
