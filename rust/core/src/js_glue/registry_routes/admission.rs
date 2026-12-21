//! Resolve each route against the topology visible *before* its callbacks.
//! The existing atomic exchange consumes those observations after iteration.
use super::{Js, JsResult, Routes, Type, bind_callback, iterable};
use crate::js_glue::callback::{member, signature};

struct Batch<V> {
    owned: V,
    unique: V,
    facts: Vec<V>,
    rows: Vec<V>,
}
impl<J: Js> Routes<J> {
    pub(super) fn create(&self, hooks: J::Value) -> JsResult<J> {
        let j = self.js;
        let adapters = if j.nullish(&self.state) {
            j.call_static(&hooks, "createRegistryAdapterStore", &[])?
        } else {
            self.state.clone()
        };
        j.record_static(&[
            ("adapters", adapters),
            ("plugins", j.new_instance("Map", &[])?),
            ("listeners", j.new_instance("Set", &[])?),
            ("hooks", hooks),
        ])
    }
    pub(super) fn register(&self, providers: J::Value, adapter: J::Value) -> JsResult<J> {
        let j = self.js;
        let constructor = j.get_static(&self.get("hooks")?, "ModelError")?;
        if j.numeric(&j.get_static(&providers, "length")?) == Some(0.0) {
            return Err(self.error(
                j.string("an adapter must register at least one provider route"),
                "INVALID_ADAPTER",
            )?);
        }
        let owned = j.new_instance("Set", &[])?;
        self.exchange(&providers, &adapter, owned.clone())?;
        let token = j.record_static(&[
            ("routes", self.state.clone()),
            ("adapter", adapter),
            ("owned", owned),
            ("ModelError", constructor),
        ])?;
        let release = bind_callback(j, &token, move |[token, ..]| Self::update(j, &token, None))?;
        let replace = bind_callback(j, &token, move |[token, next, _]| Self::update(j, &token, Some(next)))?;
        signature(j, &release, "release", 0)?;
        signature(j, &replace, "", 1)?;
        j.set_static(&release, "replace", &replace)?;
        Ok(release)
    }
    fn update(js: J, token: &J::Value, next: Option<J::Value>) -> JsResult<J> {
        let [state, adapter, owned] = js.read_slots(token, ["routes", "adapter", "owned"])?;
        if js.is_undefined(&state) {
            if next.is_none() {
                return Ok(js.undefined());
            }
            return Err(js.throw(js.construct(
                &js.get_static(token, "ModelError")?,
                &[
                    js.string("a disposed adapter registration cannot replace its routes"),
                    js.string("REGISTRATION_DISPOSED"),
                ],
            )?));
        }
        let providers = if let Some(next) = next {
            next
        } else {
            // Invalidate before exchange, including on reentrant listener calls.
            for key in ["routes", "adapter", "owned"] {
                js.write_slot(token, key, &js.undefined())?;
            }
            js.array(&[])?
        };
        Self { js, state }.exchange(&providers, &adapter, owned)?;
        Ok(js.undefined())
    }
    fn exchange(&self, next: &J::Value, adapter: &J::Value, owned: J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let mut batch = Batch {
            owned,
            unique: j.new_instance("Set", &[])?,
            facts: vec![],
            rows: vec![],
        };
        let providers = self.hook("routeValues", std::slice::from_ref(next))?;
        iterable::for_each(j, &providers, |provider| self.admit_row(&mut batch, adapter, provider))?;
        let result = self.store(
            "exchange",
            &[batch.owned, j.array(&batch.rows)?, j.array(&batch.facts)?],
        )?;
        if j.truthy(&result) {
            return Err(j.error("Error", "Invalid route admission result"));
        }
        self.emit()?;
        Ok(())
    }
    fn admit_row(&self, batch: &mut Batch<J::Value>, adapter: &J::Value, provider: J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let bits = self.route_facts(&provider, batch)?;
        if !matches!(bits, 1 | 13) {
            return self.reject(batch, &provider, bits);
        }
        let args = std::slice::from_ref(&provider);
        let read = j.get_static(adapter, "providerInfo")?;
        let default = j.get_static(&self.get("hooks")?, "defaultProviderInfo")?;
        let info = if j.equal(&read, &default) {
            None
        } else {
            let info = self.hook("providerInfo", &[read, adapter.clone(), provider.clone()])?;
            if !self.metadata_matches(&info, &provider)? {
                return self.reject(batch, &provider, bits);
            }
            Some(info)
        };
        batch.facts.push(j.number(f64::from(bits | 16)));
        j.call_static(&batch.unique, "add", args)?;
        let [id, name] = if let Some(info) = info {
            j.read_slots(&info, ["id", "name"])?
        } else {
            [provider.clone(), provider.clone()]
        };
        let metadata = j.record_static(&[("id", id), ("name", name)])?;
        let retry = self.adapter_retry(adapter, provider)?;
        batch.rows.push(j.record_static(&[
            ("adapter", adapter.clone()),
            ("provider", metadata),
            ("retryPolicy", retry),
        ])?);
        Ok(())
    }
    fn route_facts(&self, p: &J::Value, batch: &Batch<J::Value>) -> JsResult<J, u8> {
        let j = self.js;
        if j.type_of(p) != Type::String || j.equal(p, &j.string("")) {
            return Ok(0);
        }
        let args = std::slice::from_ref(p);
        if j.truthy(&j.call_static(&batch.unique, "has", args)?) {
            return Ok(3);
        }
        if !j.truthy(&self.store("has", args)?) {
            return Ok(1);
        }
        Ok(if j.truthy(&j.call_static(&batch.owned, "has", args)?) {
            13
        } else {
            5
        })
    }
    fn metadata_matches(&self, info: &J::Value, p: &J::Value) -> JsResult<J, bool> {
        let j = self.js;
        if j.type_of(&j.get_static(info, "id")?) != Type::String
            || !j.equal(&j.get_static(info, "id")?, p)
            || j.type_of(&j.get_static(info, "name")?) != Type::String
        {
            return Ok(false);
        }
        let name = j.get_static(info, "name")?;
        Ok(j.numeric(&j.get_static(&name, "length")?) != Some(0.0))
    }
    fn adapter_retry(&self, adapter: &J::Value, provider: J::Value) -> JsResult<J> {
        let j = self.js;
        let policy = self.hook("retryPolicy", &[adapter.clone(), provider.clone()])?;
        if !j.nullish(&policy) {
            return Ok(policy);
        }
        let store = self.get("adapters")?;
        if j.truthy(&j.get_static(&store, "retry")?) {
            let object = j.get_static(&j.global()?, "Object")?;
            let freeze = member(j, &object, "freeze")?;
            let retry = j.object()?;
            j.spread(&retry, j.get_static(&store, "retry")?)?;
            return freeze(&[retry]);
        }
        let label = j.call_static(
            &j.string("provider \""),
            "concat",
            &[provider, j.string("\" retryPolicy")],
        )?;
        j.call_static(&self.get("hooks")?, "resolveRetryPolicy", &[j.undefined(), label])
    }
    fn reject(&self, batch: &mut Batch<J::Value>, provider: &J::Value, bits: u8) -> JsResult<J, ()> {
        let j = self.js;
        batch.facts.push(j.number(f64::from(bits)));
        let code = self.store(
            "exchange",
            &[batch.owned.clone(), j.array(&[])?, j.array(&batch.facts)?],
        )?;
        let message = |a, b| j.call_static(&j.string(a), "concat", &[provider.clone(), j.string(b)]);
        let (text, reason) = match j.numeric(&code) {
            Some(1.0) => (
                j.string("adapter provider route names must be non-empty strings"),
                "INVALID_ADAPTER",
            ),
            Some(2.0) => (
                message("an adapter for provider route \"", "\" is already registered")?,
                "DUPLICATE_ADAPTER",
            ),
            Some(3.0) => (
                message(
                    "adapter metadata for route \"",
                    "\" must preserve its id and carry a non-empty name",
                )?,
                "INVALID_ADAPTER",
            ),
            _ => return Err(j.error("Error", "Invalid route admission result")),
        };
        Err(self.error(text, reason)?)
    }
}
