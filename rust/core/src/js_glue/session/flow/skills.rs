//! A provider lookup under the session's skill operation deadline.
use super::{Flow, Js, JsResult};
use crate::js_glue::{callback::member, promise::promise};

enum Lookup<J: Js> {
    /// The provider's reply, or the error of a call that did not start.
    Catalog { catalog: J::Value, reply: JsResult<J> },
    /// Nothing to look up, or a preparation that answers for itself.
    Done(J::Value),
}

impl<J: Js> Flow<J> {
    pub(super) fn discover_skills(&self, owner: &J::Value, input: [J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        promise(js, |job| {
            let lookup = self.start_lookup(owner, input);
            async move {
                let (catalog, reply) = match lookup? {
                    Lookup::Done(value) => return Ok(value),
                    Lookup::Catalog { catalog, reply } => (catalog, reply),
                };
                let (catalog, outcome) = match reply {
                    Ok(value) => job.settle_bound(value, catalog).await,
                    Err(error) => (catalog, Err(error)),
                };
                finish(js, &catalog, outcome)
            }
        })
    }

    fn start_lookup(&self, owner: &J::Value, [signal, pending]: [J::Value; 2]) -> JsResult<J, Lookup<J>> {
        let js = self.js;
        let catalog = js.get_static(owner, "skills")?;
        let cwd = js.get_static(&js.get_static(owner, "options")?, "skillCwd")?;
        let location = js.object()?;
        if !js.is_undefined(&cwd) {
            js.extend(&location, &[("cwd", cwd)])?;
        }
        if js.truthy(&js.opt_get_static(&pending, "length")?) {
            let context = lookup_context(js, &signal, &location)?;
            let definition = js.get_static(owner, "definition")?;
            let prepared = self.h("prepareSkills", &[definition, catalog, pending, context])?;
            return Ok(Lookup::Done(prepared));
        }
        if js.is_undefined(&catalog) {
            return Ok(Lookup::Done(catalog));
        }
        let scoped = self.skill_signal(owner, signal)?;
        let start = || {
            js.call_static(&scoped, "throwIfAborted", &[])?;
            let discover = member(js, &catalog, "discover")?;
            js.extend(&location, &[("signal", scoped.clone())])?;
            discover(&[location])
        };
        let reply = start();
        Ok(Lookup::Catalog { catalog, reply })
    }

    fn skill_signal(&self, owner: &J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.get_static(&js.get_static(owner, "definition")?, "skillOptions")?;
        let limit = js.get_static(&options, "operationTimeoutMs")?;
        if js.is_undefined(&limit) {
            return Ok(signal);
        }
        let api = js.global_value("AbortSignal")?;
        let any = member(js, &api, "any")?;
        let deadline = js.call_static(&api, "timeout", &[limit])?;
        any(&[js.array(&[signal, deadline])?])
    }
}

/// Drop activations that a failed lookup can no longer confirm.
fn finish<J: Js>(js: J, catalog: &J::Value, outcome: JsResult<J>) -> JsResult<J> {
    if outcome.is_err() {
        js.call_static(catalog, "clearActivations", &[])?;
    }
    outcome.map(|_| js.undefined())
}

fn lookup_context<J: Js>(js: J, signal: &J::Value, location: &J::Value) -> JsResult<J> {
    let lookup = js.variadic(location, |js, location, args| {
        let scoped = args.first().cloned().unwrap_or_else(|| js.undefined());
        if js.is_undefined(&scoped) {
            return Ok(location);
        }
        let options = js.object()?;
        js.spread(&options, location)?;
        js.extend(&options, &[("signal", scoped)])?;
        Ok(options)
    })?;
    js.record_static(&[
        ("signal", signal.clone()),
        ("skillLookup", lookup),
        ("clearPending", js.entry("skillsPending", |js, _| Ok(js.undefined()))?),
    ])
}
