use super::{Js, JsResult, callback, leaf_effect as effect, platform::timeout};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let platform = js.get(args, "0")?;
    let diagnostic = js.get(args, "1")?;
    let state = js.record(&[
        ("platform", platform),
        ("diagnostic", diagnostic),
        ("closed", js.boolean(false)),
        ("timers", js.new_instance("Set", &[])?),
        ("listeners", js.new_instance("Set", &[])?),
        ("scopes", js.new_instance("Set", &[])?),
    ])?;
    callback::bind_callback(js, &state, move |[state, action, args]| {
        let resources = Resources { js, state };
        let name = js.text(&action).unwrap_or_default();
        match name.as_str() {
            "pendingTimers" => js.get_static(&resources.field("timers")?, "size"),
            "pendingListeners" => js.get_static(&resources.field("listeners")?, "size"),
            "isClosed" => resources.field("closed"),
            "close" => {
                resources.close()?;
                Ok(js.undefined())
            }
            _ => {
                resources.assert_open()?;
                let first = js.get(&args, "0")?;
                let second = js.get(&args, "1")?;
                match name.as_str() {
                    "after" => resources.after(first, second),
                    "onAbort" => resources.on_abort(first, second),
                    _ => resources.cancellation(first, second),
                }
            }
        }
    })
}

struct Resources<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Resources<J> {
    fn field(&self, name: &'static str) -> JsResult<J> {
        self.js.get_static(&self.state, name)
    }

    fn assert_open(&self) -> JsResult<J, ()> {
        if self.js.truthy(&self.field("closed")?) {
            Err(self.js.error("Error", "Runtime resources are closed"))
        } else {
            Ok(())
        }
    }

    fn after(&self, delay: J::Value, callback: J::Value) -> JsResult<J> {
        self.assert_open()?;
        let js = self.js;
        timeout(js, &delay, true)?;
        let state = js.record(&[
            ("group", self.field("timers")?),
            ("callback", callback),
            ("cancel", js.undefined()),
        ])?;
        let release = init_release(js, &state, false)?;
        let fire = callback::bind_callback(js, &state, move |[state, _, _]| fire(js, &state, false))?;
        match js.call_static(&self.field("platform")?, "after", &[delay, fire]) {
            Ok(cancel) => js.set(&state, "cancel", &cancel)?,
            Err(error) => {
                let original = js.caught(error)?;
                release_entry(js, &state, false)?;
                return Err(js.throw(original));
            }
        }
        Ok(release)
    }

    fn on_abort(&self, signal: J::Value, callback: J::Value) -> JsResult<J> {
        self.assert_open()?;
        let js = self.js;
        let state = js.record(&[
            ("group", self.field("listeners")?),
            ("callback", callback),
            ("signal", signal.clone()),
        ])?;
        let handler = callback::bind_callback(js, &state, move |[state, _, _]| fire(js, &state, true))?;
        js.set(&state, "handler", &handler)?;
        let release = init_release(js, &state, true)?;
        let result = js.listen(&signal, &handler).and_then(|()| {
            if js.truthy(&js.get_static(&signal, "aborted")?) {
                fire(js, &state, true)?;
            }
            Ok(())
        });
        if let Err(error) = result {
            let original = js.caught(error)?;
            release_entry(js, &state, true)?;
            return Err(js.throw(original));
        }
        Ok(release)
    }

    fn cancellation(&self, signals: J::Value, delay: J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.is_undefined(&delay) {
            timeout(js, &delay, false)?;
        }
        let controller = js.call_static(&self.field("platform")?, "controller", &[])?;
        let scope = js.record(&[
            ("controller", controller.clone()),
            ("scopes", self.field("scopes")?),
            ("releases", js.array(&[])?),
            ("disposed", js.boolean(false)),
        ])?;
        let shutdown =
            callback::bind_callback(js, &scope, move |[scope, _, _]| abort_scope(js, &scope, js.undefined()))?;
        js.define(&scope, "shutdown", &shutdown)?;
        js.call_static(&self.field("scopes")?, "add", &[shutdown])?;
        if let Err(error) = self.attach(&scope, &signals, delay) {
            let original = js.caught(error)?;
            dispose_scope(js, &scope)?;
            return Err(js.throw(original));
        }
        let cancel = callback::bind_callback(js, &scope, move |[scope, code, _]| abort_scope(js, &scope, code))?;
        let dispose = callback::bind_callback(js, &scope, move |[scope, _, _]| dispose_scope(js, &scope))?;
        effect::freeze(
            js,
            js.record(&[
                ("signal", js.get_static(&controller, "signal")?),
                ("cancel", cancel),
                ("dispose", dispose),
            ])?,
        )
    }

    fn attach(&self, scope: &J::Value, signals: &J::Value, delay: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let diagnostic = self.field("diagnostic")?;
        let releases = js.get_static(scope, "releases")?;
        let disposed = || js.get_static(scope, "disposed").map(|value| js.truthy(&value));
        super::iterable::for_each_until(js, signals, |signal| {
            if disposed()? {
                return Ok(false);
            }
            let data = js.record(&[
                ("scope", scope.clone()),
                ("signal", signal.clone()),
                ("diagnostic", diagnostic.clone()),
            ])?;
            let abort = callback::bind_callback(js, &data, move |[data, _, _]| {
                let reason = js.get_static(&js.get_static(&data, "signal")?, "reason")?;
                let code = js.invoke(&js.get_static(&data, "diagnostic")?, &js.undefined(), &[reason])?;
                abort_scope(js, &js.get_static(&data, "scope")?, code)
            })?;
            let release = self.on_abort(signal, abort)?;
            if disposed()? {
                js.invoke(&release, &js.undefined(), &[])?;
            } else {
                js.call_static(&releases, "push", &[release])?;
            }
            Ok(true)
        })?;
        if !disposed()? && !js.is_undefined(&delay) {
            let abort =
                callback::bind_callback(js, scope, move |[scope, _, _]| abort_scope(js, &scope, js.undefined()))?;
            let release = self.after(delay, abort)?;
            js.call_static(&releases, "push", &[release])?;
        }
        Ok(())
    }

    fn close(&self) -> JsResult<J, ()> {
        let js = self.js;
        if js.truthy(&self.field("closed")?) {
            return Ok(());
        }
        js.set(&self.state, "closed", &js.boolean(true))?;
        for field in ["scopes", "timers", "listeners"] {
            let entries = js.call_static(&js.global_value("Array")?, "from", &[self.field(field)?])?;
            for release in js.elements(&entries)? {
                js.invoke(&release, &js.undefined(), &[])?;
            }
        }
        Ok(())
    }
}

fn init_release<J: Js>(js: J, state: &J::Value, listener: bool) -> JsResult<J> {
    let release = callback::bind_callback(js, state, move |[state, _, _]| {
        release_entry(js, &state, listener)?;
        Ok(js.undefined())
    })?;
    js.set(state, "release", &release)?;
    js.call_static(&js.get_static(state, "group")?, "add", std::slice::from_ref(&release))?;
    Ok(release)
}

fn release_entry<J: Js>(js: J, state: &J::Value, listener: bool) -> JsResult<J, bool> {
    let group = js.get_static(state, "group")?;
    let release = js.get_static(state, "release")?;
    if !js.truthy(&js.call_static(&group, "delete", &[release])?) {
        return Ok(false);
    }
    if listener {
        js.unlisten(&js.get_static(state, "signal")?, &js.get_static(state, "handler")?)?;
    } else {
        let cancel = js.get_static(state, "cancel")?;
        if !js.is_undefined(&cancel) {
            js.invoke(&cancel, &js.undefined(), &[])?;
        }
    }
    Ok(true)
}

fn fire<J: Js>(js: J, state: &J::Value, listener: bool) -> JsResult<J> {
    if release_entry(js, state, listener)? {
        js.invoke(&js.get_static(state, "callback")?, &js.undefined(), &[])?;
    }
    Ok(js.undefined())
}

fn dispose_scope<J: Js>(js: J, scope: &J::Value) -> JsResult<J> {
    if !js.truthy(&js.get_static(scope, "disposed")?) {
        js.set(scope, "disposed", &js.boolean(true))?;
        let group = js.get_static(scope, "scopes")?;
        js.call_static(&group, "delete", &[js.get_static(scope, "shutdown")?])?;
        let entries = js.get_static(scope, "releases")?;
        let entries = js.call_static(&entries, "splice", &[js.number(0.0)])?;
        for release in js.elements(&entries)?.into_iter().rev() {
            js.invoke(&release, &js.undefined(), &[])?;
        }
    }
    Ok(js.undefined())
}

fn abort_scope<J: Js>(js: J, scope: &J::Value, code: J::Value) -> JsResult<J> {
    let reason = js.new_instance("Error", &[js.string("Runtime operation was cancelled")])?;
    if !js.is_undefined(&code) {
        js.set(&reason, "code", &code)?;
    }
    js.call_static(&js.get_static(scope, "controller")?, "abort", &[reason])?;
    dispose_scope(js, scope)
}
