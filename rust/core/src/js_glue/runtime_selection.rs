mod run_profiles;
use super::{Js, JsResult, Type};
use crate::runtime::policy::{BindingPersistence, binding_persistence, preserve_runtime_backend};

pub(super) fn install<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let diagnostic = js.get(args, "5")?;
    if js.type_of(&diagnostic) == Type::Function {
        js.member_diagnostic(Some(diagnostic));
    }
    let current = js.get(args, "0")?;
    let backend = js.get(args, "1")?;
    let binding = js.get(args, "2")?;
    let can_finalize = js.get(args, "3")?;
    let can_finalize = if js.is_undefined(&can_finalize) {
        finalizers(js)?
    } else {
        js.truthy(&can_finalize)
    };
    let selected = js.opt_get(&current, "backend")?;
    if preserve_runtime_backend(js.text(&selected).as_deref()) {
        return Ok(current);
    }

    super::definition_host::scalar::install();
    let persistence = binding_persistence(js.text(&backend).as_deref(), can_finalize);
    let selection = js.record_static(&[
        ("backend", backend),
        ("binding", binding.clone()),
        ("providerBridge", js.undefined()),
        ("runProfiles", js.string(run_profiles::profiles())),
        ("canFinalizeWasm", js.boolean(can_finalize)),
    ])?;
    match persistence {
        BindingPersistence::Available => js.define(&selection, "persistent", &binding)?,
        BindingPersistence::Disabled => {}
        BindingPersistence::WithFinalizers => define_persistent(js, &selection, binding)?,
    }
    let encoder = js.get(args, "4")?;
    if !js.is_undefined(&encoder) {
        js.define(&selection, "encodeNativeContext", &encoder)?;
    }
    Ok(selection)
}

fn define_persistent<J: Js>(js: J, selection: &J::Value, binding: J::Value) -> JsResult<J, ()> {
    let get = js.function(move |_| {
        Ok(if finalizers(js)? {
            binding.clone()
        } else {
            js.undefined()
        })
    })?;
    let descriptor = js.record(&[("get", get)])?;
    js.call(
        &js.global_value("Object")?,
        "defineProperty",
        &[selection.clone(), js.string("persistent"), descriptor],
    )?;
    Ok(())
}

fn finalizers<J: Js>(js: J) -> JsResult<J, bool> {
    Ok(js.type_of(&js.global_value("FinalizationRegistry")?) == Type::Function)
}
