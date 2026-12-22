use super::{Catalog, Entry, Js, JsResult};
use crate::js_glue::session::freeze;
use std::{cell::Cell, rc::Rc};

type Generation<J> = (<J as Js>::Value, <J as Js>::Value);

impl<J: Js> Catalog<J> {
    pub(super) fn generation(&self, source: &J::Value) -> JsResult<J, Generation<J>> {
        let js = self.js;
        // Preserve availability checks on the live adapter response.
        if !js.equal(&js.get(source, "state")?, &js.string("static"))
            && !js.equal(&js.get(source, "state")?, &js.string("fresh"))
            && !js.equal(&js.get(source, "state")?, &js.string("empty"))
        {
            return Err(self.error("Adapter catalog is unavailable", "MODEL_CATALOG_UNAVAILABLE")?);
        }
        let state = js.get(source, "state")?;
        let models = self.hook(
            "deepFreeze",
            &[js.global_call("structuredClone", &[js.get(source, "models")?])?],
        )?;
        Ok((state, models))
    }

    pub(super) fn publish(
        self: &Rc<Self>,
        lease: &J::Value,
        (entry, provider): (&Entry<J>, &J::Value),
        generation: Option<Generation<J>>,
    ) -> JsResult<J> {
        let js = self.js;
        let now = self.clock()?;
        let published = Rc::new(Cell::new(None));
        let result = Rc::clone(&published);
        let catalog = Rc::clone(self);
        let entry = Rc::clone(entry);
        let provider = provider.clone();
        let publish = js.function(move |_| {
            let snapshot = match generation.as_ref() {
                Some((state, models)) => catalog.success((&entry, &provider), (state, models), now)?,
                None => catalog.failure(&entry, &provider, now)?,
            };
            result.set(Some(snapshot));
            Ok(js.undefined())
        })?;
        if !js.truthy(&js.call(lease, "publish", &[publish])?) {
            return Err(self.cancelled()?);
        }
        Ok(published.take().unwrap_or_else(|| js.undefined()))
    }

    fn success(
        &self,
        (entry, provider): (&Entry<J>, &J::Value),
        (state, models): (&J::Value, &J::Value),
        now: f64,
    ) -> JsResult<J> {
        let js = self.js;
        let expires = entry.borrow_mut().cache.begin_success(now);
        let permanent = js.equal(state, &js.string("static"));
        let snapshot = js.record(&[
            ("provider", provider.clone()),
            ("state", state.clone()),
            ("revision", revision(js, entry)?),
            ("models", models.clone()),
            ("observedAt", iso(js, now)?),
        ])?;
        if !permanent {
            js.define(&snapshot, "expiresAt", &iso(js, expires)?)?;
        }
        let snapshot = self.hook("deepFreeze", &[snapshot])?;
        let mut entry = entry.borrow_mut();
        entry.cache.commit_success(permanent, expires);
        entry.good = Some(snapshot.clone());
        entry.latest = Some(snapshot.clone());
        Ok(snapshot)
    }

    fn failure(&self, entry: &Entry<J>, provider: &J::Value, now: f64) -> JsResult<J> {
        let js = self.js;
        let (retry, good) = {
            let mut entry = entry.borrow_mut();
            let retry = entry.cache.begin_failure(now);
            let good = entry.good.clone().filter(|_| entry.cache.can_serve_stale(now));
            (retry, good)
        };
        let error = freeze(
            js,
            js.record(&[
                ("code", js.string("MODEL_CATALOG_UNAVAILABLE")),
                ("stage", js.string("model-catalog")),
                ("message", js.string("Model catalog refresh did not complete")),
                ("usageCoverage", js.get(&self.hooks, "NOT_APPLICABLE_USAGE_COVERAGE")?),
                ("possiblyBilledAttemptsWithoutUsage", js.number(0.0)),
            ])?,
        )?;
        let state = if good.is_some() { "stale" } else { "unavailable" };
        let revision = revision(js, entry)?;
        let models = match good {
            Some(good) => js.get(&good, "models")?,
            None => js.array(&[])?,
        };
        let snapshot = self.hook(
            "deepFreeze",
            &[js.record(&[
                ("provider", provider.clone()),
                ("state", js.string(state)),
                ("revision", revision),
                ("models", models),
                ("observedAt", iso(js, now)?),
                ("retryAt", iso(js, retry)?),
                ("error", error),
            ])?],
        )?;
        entry.borrow_mut().latest = Some(snapshot.clone());
        Ok(snapshot)
    }
}

fn revision<J: Js>(js: J, entry: &Entry<J>) -> JsResult<J> {
    let number = entry.borrow_mut().cache.next_revision();
    js.call(&js.string("catalog-"), "concat", &[js.number(number)])
}

pub(super) fn iso<J: Js>(js: J, value: f64) -> JsResult<J> {
    js.call(&js.new_instance("Date", &[js.number(value)])?, "toISOString", &[])
}
