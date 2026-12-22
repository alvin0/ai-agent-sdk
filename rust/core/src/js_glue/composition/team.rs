mod close;
mod controls;
mod staging;

use crate::js_glue::{Js, JsResult, Type, callback::callback_with, session::freeze};

pub(in crate::js_glue) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get_static(args, "0")?;
    let operations = js.get_static(&host, "operations")?;
    js.call_static(&operations, "assertActive", &[])?;
    let team = Team {
        js,
        state: js.record_static(&[
            ("host", host),
            ("operations", operations),
            ("hooks", js.get_static(args, "3")?),
            ("onClosed", js.get_static(args, "2")?),
        ])?,
    };
    team.initialize(js.get_static(args, "1")?)?;
    team.registration()
}

struct Team<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Team<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_object_static(&self.state, key)
    }

    fn set(&self, key: &'static str, value: J::Value) -> JsResult<J, ()> {
        self.js.set_static(&self.state, key, &value)
    }

    fn field(&self, key: &'static str, field: &'static str) -> JsResult<J> {
        self.js.get_static(&self.get(key)?, field)
    }

    fn call(&self, key: &'static str, method: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.get(key)?, method, args)
    }

    fn hook(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&self.field("hooks", name)?, &js.undefined(), args)
    }

    fn error(&self, message: &str, code: &str) -> J::Error {
        let js = self.js;
        match self
            .field("hooks", "AgentSdkError")
            .and_then(|class| js.construct(&class, &[js.string(message), js.string(code)]))
        {
            Ok(error) => js.throw(error),
            Err(error) => error,
        }
    }

    fn callback(&self, handler: impl Fn(Self, &[J::Value]) -> JsResult<J> + 'static) -> JsResult<J> {
        callback_with(self.js, &self.state, move |js, state, args| {
            handler(Self { js, state }, args)
        })
    }

    fn registration(&self) -> JsResult<J> {
        let js = self.js;
        let id = self.field("team", "id")?;
        let member_names = self.call("sessions", "keys", &[])?;
        let member_names = js.call(&js.global_value("Array")?, "from", &[member_names])?;
        let view = js.record_static(&[("id", id.clone()), ("memberNames", freeze(js, member_names)?)])?;
        let dispatch = js.function5(move |[state, name, first, second, third]| {
            let name = js.text(&name).unwrap_or_default();
            Self { js, state }.view_method(&name, [first, second, third])
        })?;
        let names = ["linkAgent", "sendMessage", "session", "run", "close"].map(|name| js.string(name));
        self.hook(
            "bindCompositionMethods",
            &[
                view.clone(),
                dispatch,
                self.state.clone(),
                js.array(&names)?,
                js.boolean(true),
            ],
        )?;
        let registration = js.record_static(&[
            ("id", id),
            ("view", freeze(js, view)?),
            (
                "closeForRuntime",
                self.callback(|team, args| team.close_for_runtime(team.arg(args, 0)))?,
            ),
        ])?;
        self.set("registration", registration.clone())?;
        Ok(registration)
    }

    fn arg(&self, args: &[J::Value], index: usize) -> J::Value {
        args.get(index).cloned().unwrap_or_else(|| self.js.undefined())
    }

    fn view_method(&self, name: &str, [first, second, third]: [J::Value; 3]) -> JsResult<J> {
        match name {
            "close" => self.close(first),
            "session" => self.session(first),
            "linkAgent" => self.link(first),
            "sendMessage" => self.send(first),
            _ => self.run(first, second, third),
        }
    }

    fn assert_active(&self) -> JsResult<J, ()> {
        self.call("operations", "assertActive", &[])?;
        if self.js.truthy(&self.get("closed")?) {
            return Err(self.error("Runtime team is closed", "TEAM_CLOSED"));
        }
        Ok(())
    }

    fn session(&self, name: J::Value) -> JsResult<J> {
        self.assert_active()?;
        let session = self.call("sessions", "get", &[self.hook("memberName", &[name])?])?;
        if self.js.is_undefined(&session) {
            return Err(self.error("Runtime team member is unavailable", "TEAM_OPTIONS_INVALID"));
        }
        Ok(session)
    }

    fn put_defined(&self, target: &J::Value, name: &str, value: J::Value) -> JsResult<J, ()> {
        if !self.js.is_undefined(&value) {
            self.js.define(target, name, &value)?;
        }
        Ok(())
    }

    fn copy_defined(&self, target: &J::Value, source: &J::Value, keys: &[&str]) -> JsResult<J, ()> {
        for key in keys {
            self.put_defined(target, key, self.js.get(source, key)?)?;
        }
        Ok(())
    }

    fn noop(&self) -> JsResult<J> {
        let js = self.js;
        js.function(move |_| Ok(js.undefined()))
    }
}
