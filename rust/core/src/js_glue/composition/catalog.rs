mod flight;
mod publication;

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use crate::{
    catalog_cache::{CacheAction, CatalogCache},
    js_glue::{Js, JsResult, callback::call_value, callback::callback_with},
};

use self::flight::Flight;

type Entry<J> = Rc<RefCell<CatalogEntry<J>>>;

struct CatalogEntry<J: Js> {
    cache: CatalogCache,
    good: Option<J::Value>,
    latest: Option<J::Value>,
    flight: Option<Rc<Flight<J>>>,
}

type Entries<J> = Rc<RefCell<HashMap<Vec<u16>, Entry<J>>>>;

struct Catalog<J: Js> {
    js: J,
    hooks: J::Value,
    topology: J::Value,
    resources: J::Value,
    platform: J::Value,
    registry: J::Value,
    operations: J::Value,
    policy: J::Value,
    entries: Entries<J>,
}

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let dependencies = js.get(args, "0")?;
    let hooks = js.get(args, "3")?;
    let resources = js.get(&dependencies, "resources")?;
    let policy = js.invoke(
        &js.get(&hooks, "resolveCatalogPolicy")?,
        &js.undefined(),
        &[js.get(args, "2")?],
    )?;
    let state = js.record_static(&[
        ("hooks", hooks),
        ("topology", js.get(args, "1")?),
        ("platform", js.get(&resources, "platform")?),
        ("resources", resources),
        ("registry", js.get(&dependencies, "registry")?),
        ("operations", js.get(&dependencies, "operations")?),
        ("policy", policy),
    ])?;
    let entries = Entries::<J>::default();
    let cache = Rc::clone(&entries);
    let get = super::super::callback::bind_callback(js, &state, move |[state, route, options]| {
        let catalog = Rc::new(Catalog {
            js,
            hooks: js.get_static(&state, "hooks")?,
            topology: js.get_static(&state, "topology")?,
            resources: js.get_static(&state, "resources")?,
            platform: js.get_static(&state, "platform")?,
            registry: js.get_static(&state, "registry")?,
            operations: js.get_static(&state, "operations")?,
            policy: js.get_static(&state, "policy")?,
            entries: Rc::clone(&cache),
        });
        catalog.get(route, options)
    })?;
    let dispose = js.function(move |_| {
        entries.borrow_mut().clear();
        Ok(js.undefined())
    })?;
    js.record(&[("get", get), ("dispose", dispose)])
}

impl<J: Js> Catalog<J> {
    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js
            .invoke(&self.js.get(&self.hooks, name)?, &self.js.undefined(), args)
    }

    fn error(&self, message: &str, code: &str) -> JsResult<J, J::Error> {
        let js = self.js;
        Ok(js.throw(js.construct(
            &js.get(&self.hooks, "AgentSdkError")?,
            &[js.string(message), js.string(code)],
        )?))
    }

    fn cancelled(&self) -> JsResult<J, J::Error> {
        self.error("Model catalog request was cancelled", "RUNTIME_OPERATION_ABORTED")
    }

    fn clock(&self) -> JsResult<J, f64> {
        let js = self.js;
        let now = js.call(&self.platform, "wallNow", &[])?;
        Ok(js.numeric(&now).unwrap_or(f64::NAN))
    }

    fn get(self: &Rc<Self>, route: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let route = self.hook("captureCatalogRoute", &[route])?;
        let options = self.hook("captureCatalogOptions", &[options])?;
        let compare = js.function(move |[row, _, _]| Ok(js.boolean(js.equal(&js.get(&row, "route")?, &route))))?;
        let provider = js.call(&self.topology, "find", &[compare])?;
        let ctor = js.global_value("Promise")?;
        if js.is_undefined(&provider) {
            let error = self.error("Model catalog route is unavailable", "MODEL_CATALOG_ROUTE_UNAVAILABLE")?;
            return js.call(&ctor, "reject", &[js.caught(error)?]);
        }
        let signal = js.get(&options, "signal")?;
        if js.truthy(&js.opt_get(&signal, "aborted")?) {
            return js.call(&ctor, "reject", &[js.caught(self.cancelled()?)?]);
        }
        let entry = self.entry(&provider)?;
        let active = entry.borrow().flight.clone();
        if let Some(active) = active {
            return active.join(self, signal);
        }
        let now = self.clock()?;
        let force = js.equal(&js.get(&options, "refresh")?, &js.string("force"));
        let cached = {
            let entry = entry.borrow();
            match entry.cache.reuse(now, force) {
                CacheAction::Good => entry.good.clone(),
                CacheAction::Latest => entry.latest.clone(),
                CacheAction::Refresh => None,
            }
        };
        if let Some(snapshot) = cached {
            return js.call(&ctor, "resolve", &[snapshot]);
        }
        self.start(entry, provider)?.join(self, signal)
    }

    fn entry(&self, provider: &J::Value) -> JsResult<J, Entry<J>> {
        let js = self.js;
        let key = js.call(
            &js.string(""),
            "concat",
            &[
                js.get(provider, "pluginId")?,
                js.string("\0"),
                js.get(provider, "route")?,
            ],
        )?;
        let key = crate::js_json_utf16::units(super::from_host(js, key)?.as_str().unwrap_or_default());
        if let Some(entry) = self.entries.borrow().get(&key) {
            return Ok(Rc::clone(entry));
        }
        let duration = |name| -> JsResult<J, f64> { Ok(js.numeric(&js.get(&self.policy, name)?).unwrap_or_default()) };
        let entry = Rc::new(RefCell::new(CatalogEntry {
            cache: CatalogCache::new(
                duration("freshTtlMs")?,
                duration("staleTtlMs")?,
                duration("failureRetryMs")?,
                duration("maxFailureRetryMs")?,
            ),
            good: None,
            latest: None,
            flight: None,
        }));
        self.entries.borrow_mut().insert(key, Rc::clone(&entry));
        Ok(entry)
    }

    fn start(self: &Rc<Self>, entry: Entry<J>, provider: J::Value) -> JsResult<J, Rc<Flight<J>>> {
        let js = self.js;
        let controller = js.call(&self.platform, "controller", &[])?;
        let options = js.record(&[("signal", js.get(&controller, "signal")?)])?;
        let catalog = Rc::clone(self);
        let for_work = Rc::clone(&entry);
        let work = callback_with(js, &provider, move |_, provider, args| {
            catalog.refresh(
                Rc::clone(&for_work),
                provider,
                args.first().cloned().unwrap_or_else(|| js.undefined()),
            )
        })?;
        let task = js.call(
            &self.operations,
            "execute",
            &[js.string("model-catalog"), options, work],
        )?;
        Flight::start(js, &entry, controller, task)
    }

    fn refresh(self: &Rc<Self>, entry: Entry<J>, provider: J::Value, lease: J::Value) -> JsResult<J> {
        let catalog = Rc::clone(self);
        let js = self.js;
        crate::js_glue::promise::promise(js, |scope| async move {
            let signal = js.get(&lease, "signal")?;
            let discovered = call_value(js, &scope, "composition.catalog.discover", || {
                let route = js.get(&provider, "route")?;
                let options = js.record(&[("signal", signal.clone()), ("refresh", js.string("force"))])?;
                js.call(&catalog.registry, "modelCatalog", &[route, options])
            })
            .await;
            let success = discovered.and_then(|source| {
                catalog.ensure_active(&signal)?;
                let generation = catalog.generation(&source)?;
                catalog.publish(&lease, (&entry, &provider), Some(generation))
            });
            match success {
                Ok(snapshot) => Ok(snapshot),
                Err(_) => {
                    catalog.ensure_active(&signal)?;
                    catalog.publish(&lease, (&entry, &provider), None)
                }
            }
        })
    }

    fn ensure_active(&self, signal: &J::Value) -> JsResult<J, ()> {
        if self.js.truthy(&self.js.get(signal, "aborted")?) {
            return Err(self.cancelled()?);
        }
        Ok(())
    }
}
