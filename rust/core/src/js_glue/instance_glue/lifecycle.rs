//! Lifecycle hook classes: the registry captures its sources; the scope keeps its identity and
//! opens the Rust hook driver.

use super::super::{Js, JsResult};

/// `LifecycleRegistry`: `sources = captureHookSources(config)`.
pub(super) fn registry<J: Js>(js: J, instance: &J::Value, params: Vec<J::Value>, hooks: &J::Value) -> JsResult<J> {
    js.set_static(instance, "sources", &js.undefined())?;
    let config = params.into_iter().next().unwrap_or_else(|| js.undefined());
    let sources = js.invoke(&js.get_static(hooks, "captureHookSources")?, &js.undefined(), &[config])?;
    js.set_static(instance, "sources", &sources)?;
    Ok(js.undefined())
}

/// `LifecycleScope`: `driver` exists before the parameter properties; the driver opens last.
pub(super) fn scope<J: Js>(js: J, instance: &J::Value, params: Vec<J::Value>, hooks: &J::Value) -> JsResult<J> {
    let mut params = params.into_iter();
    let mut next = || params.next().unwrap_or_else(|| js.undefined());
    let (registry, identity, signal, options) = (next(), next(), next(), next());
    js.set_static(instance, "driver", &js.undefined())?;
    js.set_static(instance, "registry", &registry)?;
    js.set_static(instance, "identity", &identity)?;
    js.set_static(instance, "signal", &signal)?;
    let request = js.array(&[
        js.string("scope"),
        registry,
        identity,
        signal,
        options,
        js.get_static(hooks, "runHookScope")?,
    ])?;
    js.set_static(
        instance,
        "driver",
        &super::super::hook_registry::dispatch(js, &request)?,
    )?;
    Ok(js.undefined())
}
