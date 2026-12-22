mod options;

use super::{Js, JsResult, overlay};
use crate::{
    js_glue::{callback::bind_callback, composition::from_host, sync_policy},
    team::TeamSurface,
};
use std::rc::Rc;

pub(super) fn connect<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let team_id = js.get(&args, "0")?;
    let emit = js.get(&args, "1")?;
    let listening = js.get(&args, "2")?;
    let ancestry = js.get(&args, "3")?;
    let surface = Rc::new(TeamSurface::default());
    let state = js.record(&[
        ("ancestry", ancestry),
        ("emit", emit),
        ("listening", listening),
        ("hooks", hooks),
        ("team", js.object()?),
    ])?;
    let observation = Observation { js, state, surface };
    let init = js.record(&[
        ("teamId", team_id),
        ("liveAncestry", js.boolean(true)),
        ("origin", observation.now()?),
    ])?;
    observation.call(js.string("init"), init, js.undefined())?;
    let api = js.object()?;
    for method in ["call", "record", "bind", "options"] {
        let surface = Rc::clone(&observation.surface);
        let function = js.function5(move |[state, a, b, c, _]| {
            let observation = Observation {
                js,
                state,
                surface: Rc::clone(&surface),
            };
            match method {
                "call" => observation.call(a, b, c),
                "record" => observation.record(a),
                "bind" => {
                    js.set(&observation.state, "team", &a)?;
                    Ok(js.undefined())
                }
                _ => observation.options(a, b),
            }
        })?;
        let function = js.bind_private(&function, &[js.undefined(), observation.state.clone()])?;
        js.set(&api, method, &function)?;
    }
    Ok(api)
}

struct Observation<J: Js> {
    js: J,
    state: J::Value,
    surface: Rc<TeamSurface>,
}

impl<J: Js> Observation<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn now(&self) -> JsResult<J> {
        self.js.call(&self.js.global_value("performance")?, "now", &[])
    }

    fn call(&self, op: J::Value, input: J::Value, original: J::Value) -> JsResult<J> {
        let js = self.js;
        let op = js.text(&op).unwrap_or_default();
        let command = format!("observation.{op}");
        let input = from_host(js, input)?;
        let result = sync_policy::run_effects(
            js,
            |effects| self.surface.call(&command, &input, effects),
            |kind, value| {
                let value = sync_policy::decode(js, value)?;
                from_host(js, self.effect(kind, value, &original)?)
            },
        )?;
        sync_policy::decode(js, result)
    }

    fn hook(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("hooks")?, method, args)
    }

    fn record(&self, original: J::Value) -> JsResult<J> {
        let js = self.js;
        let kind = js.get(&original, "kind")?;
        let input = js.record(&[("kind", kind.clone())])?;
        if js.equal(&kind, &js.string("spawn-failed")) {
            js.define(&input, "member", &js.get(&original, "member")?)?;
        }
        self.call(js.string("record"), input, original)
    }

    fn effect(&self, kind: &str, value: J::Value, original: &J::Value) -> JsResult<J> {
        let js = self.js;
        match kind {
            "childDepth" => js.get(&self.get("ancestry")?, "depth"),
            "ancestry" => {
                let source = self.get("ancestry")?;
                let depth = js.get(&source, "depth")?;
                let parent = js.get(&source, "parentTeamId")?;
                if js.is_undefined(&parent) {
                    js.record(&[("depth", depth)])
                } else {
                    js.record(&[("depth", depth), ("parentTeamId", js.get(&source, "parentTeamId")?)])
                }
            }
            "now" => self.now(),
            "date" => js.call(&js.new_instance("Date", &[])?, "toISOString", &[]),
            "listening" => js.invoke(&self.get("listening")?, &js.undefined(), &[]),
            "record" => Ok(original.clone()),
            "emit" => js.invoke(
                &self.get("emit")?,
                &js.undefined(),
                &[self.hook("deepCloneFreeze", &[value])?],
            ),
            "runEnd" => self.hook("progressActivity", &[self.get("team")?, value]),
            "addUsage" => self.hook("addUsageCounters", &[value]),
            "claim" => self.claim(original),
            _ => Ok(js.undefined()),
        }
    }

    fn claim(&self, event: &J::Value) -> JsResult<J> {
        let js = self.js;
        let hooks = self.get("hooks")?;
        let mut owners = js.get(&hooks, "eventOwners")?;
        if js.is_undefined(&owners) {
            owners = js.new_instance("WeakSet", &[])?;
            js.set(&hooks, "eventOwners", &owners)?;
        }
        let key = std::slice::from_ref(event);
        if js.truthy(&js.call(&owners, "has", key)?) {
            return Ok(js.boolean(false));
        }
        js.call(&owners, "add", key)?;
        Ok(js.boolean(true))
    }
}
