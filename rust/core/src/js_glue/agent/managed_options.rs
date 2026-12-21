use super::{Js, JsResult, overlay};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let op = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let options = Options {
        js,
        value: js.get(&args, "1")?,
        hooks,
    };
    match op.as_str() {
        "limits" => options.limits(),
        "roles" => options.roles(),
        "controlPlane" => options.control_plane(js.get(&args, "2")?),
        "maxQueued" => options.max_queued(js.get(&args, "2")?),
        _ => Err(js.error("TypeError", "Unknown managed team options command")),
    }
}

struct Options<J: Js> {
    js: J,
    value: J::Value,
    hooks: J::Value,
}

impl<J: Js> Options<J> {
    fn get(&self, field: &str) -> JsResult<J> {
        self.js.get(&self.value, field)
    }

    fn default(&self, field: &str, value: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
        let got = self.get(field)?;
        if self.js.nullish(&got) { value() } else { Ok(got) }
    }

    fn positive(&self, field: &str, default: f64) -> JsResult<J> {
        let js = self.js;
        js.call(
            &self.hooks,
            "positiveInteger",
            &[self.default(field, || Ok(js.number(default)))?, js.string(field)],
        )
    }

    fn timeout(&self, field: &str, default: Option<f64>) -> JsResult<J> {
        let js = self.js;
        let value = if let Some(default) = default {
            self.default(field, || Ok(js.number(default)))?
        } else {
            if js.is_undefined(&self.get(field)?) {
                return Ok(js.undefined());
            }
            self.get(field)?
        };
        js.call(&self.hooks, "timeoutValue", &[value])
    }

    fn limits(&self) -> JsResult<J> {
        let js = self.js;
        let workers = self.positive("maxWorkers", 7.0)?;
        let dependency = self.positive("maxDependencyReportBytes", 8192.0)?;
        if js.numeric(&dependency).unwrap_or_default() < 4.0 {
            return Err(js.error("TypeError", "maxDependencyReportBytes must be at least 4"));
        }
        let fields = js.record(&[
            ("maxWorkers", workers.clone()),
            ("maxQueued", self.max_queued(workers)?),
            ("maxDependencyReportBytes", dependency),
            ("maxRetainedWorkers", self.positive("maxRetainedWorkers", 256.0)?),
            ("maxTaskBytes", self.positive("maxTaskBytes", 65536.0)?),
            ("maxSpecialtyBytes", self.positive("maxSpecialtyBytes", 8192.0)?),
            ("workerTimeoutMs", self.timeout("workerTimeoutMs", None)?),
            ("observerTimeoutMs", self.timeout("observerTimeoutMs", Some(1000.0))?),
            (
                "closeTimeoutMs",
                self.timeout("closeTimeoutMs", js.numeric(&js.get(&self.hooks, "defaultClose")?))?,
            ),
            ("spawnTimeoutMs", self.timeout("spawnTimeoutMs", None)?),
        ])?;
        js.call(&js.global_value("Object")?, "freeze", &[fields])
    }

    fn max_queued(&self, workers: J::Value) -> JsResult<J> {
        let js = self.js;
        let value = self.default("maxQueued", || {
            let max = js.global_call("Number", &[workers])?;
            let max = js.numeric(&max).unwrap_or(f64::NAN);
            Ok(js.number(if max.is_nan() { max } else { (2.0 * max).min(1024.0) }))
        })?;
        if js
            .numeric(&value)
            .is_none_or(|n| !(0.0..=1024.0).contains(&n) || n.fract() != 0.0)
        {
            return Err(js.error("TypeError", "maxQueued must be an integer between 0 and 1024"));
        }
        Ok(value)
    }

    fn roles(&self) -> JsResult<J> {
        let js = self.js;
        let roles = self.default("roles", || js.array(&[]))?;
        let entries = js.function(move |[hooks, role, _]| {
            let name = js.get(&role, "name")?;
            let role = role_settings(js, &hooks, role)?;
            js.array(&[name, role])
        })?;
        let entries = js.call(&entries, "bind", &[js.undefined(), self.hooks.clone()])?;
        let entries = js.call(&roles, "map", &[entries])?;
        let map = js.new_instance("Map", &[entries])?;
        let original = self.default("roles", || js.array(&[]))?;
        if !js.equal(&js.get(&map, "size")?, &js.get(&original, "length")?) {
            return Err(js.error("Error", "managed agent roles contain a duplicate name"));
        }
        Ok(map)
    }

    fn control_plane(&self, workers: J::Value) -> JsResult<J> {
        let js = self.js;
        let constructor = js.get(&self.hooks, "AgentTeam")?;
        if js.is_instance(&self.get("team")?, &constructor)? {
            return self.get("team");
        }
        let observation = js.opt_get(&self.get("leadSessionOptions")?, "observation")?;
        let context = js.call(&self.hooks, "teamObservationContext", &[observation])?;
        let result = overlay(js, context, &[])?;
        js.spread(&result, self.get("team")?)?;
        let members = js.opt_get(&self.get("team")?, "maxMembers")?;
        let members = if js.nullish(&members) {
            js.number(js.numeric(&workers).unwrap_or_default() + 1.0)
        } else {
            members
        };
        let overflow = js.opt_get(&self.get("team")?, "mailboxOverflow")?;
        let overflow = if js.nullish(&overflow) {
            js.string("evict-oldest")
        } else {
            overflow
        };
        js.set(&result, "maxMembers", &members)?;
        js.set(&result, "mailboxOverflow", &overflow)?;
        js.construct(&constructor, &[result])
    }
}

fn role_settings<J: Js>(js: J, hooks: &J::Value, role: J::Value) -> JsResult<J> {
    let fields = overlay(js, role.clone(), &[])?;
    if !js.is_undefined(&js.get(&role, "context")?) {
        js.set(
            &fields,
            "context",
            &js.call(hooks, "spawnContext", &[js.get(&role, "context")?])?,
        )?;
    }
    let object = js.global_value("Object")?;
    if !js.is_undefined(&js.get(&role, "tools")?) {
        let tools = js.call(&js.global_value("Array")?, "from", &[js.get(&role, "tools")?])?;
        js.set(&fields, "tools", &js.call(&object, "freeze", &[tools])?)?;
    }
    js.call(&object, "freeze", &[fields])
}
