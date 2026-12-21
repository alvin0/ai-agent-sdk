//! Link a particular pair of module instances once. No options, user
//! functions or provider values are captured by this handshake. The public
//! marker cannot return HTTP's private hooks, even when invoked directly.
use super::configuration::marker_value;
use crate::js_glue::{Js, JsResult, Type, callback::slot};
use std::{any::Any, cell::RefCell};

const LINK: &str = "@alvin0/ai-agent-sdk/copilot-http-factory-v1";
struct Pending<V> {
    factory: V,
    http: Option<V>,
}
type Slot = Option<Box<dyn Any>>;
thread_local! {
    static LINKING: RefCell<Slot> = const { RefCell::new(None) };
}
struct Restore(Slot);
impl Drop for Restore {
    fn drop(&mut self) {
        LINKING.replace(self.0.take());
    }
}

pub(super) fn register<J: Js>(js: J, factory: &J::Value, http: J::Value) -> JsResult<J> {
    let mut current = LINKING.take();
    if let Some(link) = current
        .as_deref_mut()
        .and_then(|v| v.downcast_mut::<Pending<J::Value>>())
        && js.equal(factory, &link.factory)
    {
        link.http = Some(http);
    }
    LINKING.replace(current);
    Ok(js.undefined())
}

pub(super) fn resolve<J: Js>(js: J, hooks: &J::Value) -> JsResult<J, Option<J::Value>> {
    let runtime = if js.owns_slot(hooks, "requireCopilotRuntime")? {
        "requireCopilotRuntime"
    } else if js.owns_slot(hooks, "openAiRuntime")? {
        "openAiRuntime"
    } else {
        return Ok(None);
    };
    let local = js.call_static(hooks, runtime, &[])?;
    let mut http = slot(js, hooks, "linkedHttp")?;
    if js.is_undefined(&http) {
        let factory = js.get_static(hooks, "createRuntimeHttpProvider")?;
        let link = marker_value(js, &factory, LINK)?;
        if js.type_of(&link) != Type::Object || !js.equal(&local, &js.call_static(&link, "runtime", &[])?) {
            return Ok(None);
        }
        let pending = Pending { factory, http: None };
        let _restore = Restore(LINKING.replace(Some(Box::new(pending))));
        js.call_static(&link, "link", &[])?;
        let Some(found) = LINKING
            .take()
            .and_then(|v| v.downcast::<Pending<J::Value>>().ok())
            .and_then(|p| p.http)
        else {
            return Ok(None);
        };
        js.set_static(hooks, "linkedHttp", &found)?;
        http = found;
    }
    // Different Core instances can use the same native addon. Do not infer
    // compatibility from a shared Rust thread, version or function pointer.

    let peer = js.call_static(&http, "requireProviderHttpRuntime", &[])?;
    Ok(js.equal(&local, &peer).then_some(http))
}
