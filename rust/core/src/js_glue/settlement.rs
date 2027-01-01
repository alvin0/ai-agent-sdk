use super::{Js, JsResult, promise, sync_policy};
use crate::leaf::settlement;

pub(super) fn wait<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let pending = js.get_static(args, "0")?;
    let milliseconds = js.numeric(&js.get_static(args, "1")?).unwrap_or(f64::NAN);
    let delay = settlement::delay(milliseconds).map_err(|error| sync_policy::default_fault(js, error));
    bounded(js, pending, delay)
}

pub(super) fn bounded<J: Js>(js: J, pending: J::Value, delay: JsResult<J, f64>) -> JsResult<J> {
    promise::promise(js, |scope| async move {
        let settled = settles(js, &scope, pending, delay?).await?;
        Ok(js.boolean(settled))
    })
}

async fn settles<J: Js>(js: J, scope: &promise::Scope<J>, task: J::Value, timeout: f64) -> JsResult<J, bool> {
    use crate::js_glue::promise::Deferred;

    let expire = Deferred::new(js)?;
    let yes = js.function(move |_| Ok(js.boolean(true)))?;
    let settled = js.call(&task, "then", &[yes.clone(), yes])?;
    let reject = expire.resolve;
    let elapsed = js.function(move |_| js.invoke(&reject, &js.undefined(), &[js.boolean(false)]))?;
    let timer = js.timer(timeout, &elapsed)?;
    let race = (|| {
        js.call(
            &js.global_value("Promise")?,
            "race",
            &[js.array(&[settled, expire.promise])?],
        )
    })();
    let result = scope.wait_result(race).await;
    js.clear_timer(timer)?;
    Ok(js.truthy(&result?))
}
