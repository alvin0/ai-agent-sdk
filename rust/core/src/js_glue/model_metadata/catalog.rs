use super::{
    INVALID_CATALOG, Metadata,
    values::{compare, positive_length},
};
use crate::composition::registry::catalog::{CatalogFact, CatalogState, EntryFact, Violation, entry, extent};
use crate::{
    js_glue::{Js, JsResult, Type},
    runtime::policy::decide,
};
use std::cmp::Ordering;

impl<J: Js> Metadata<J> {
    pub(super) fn catalog(&self, provider: J::Value, models: J::Value, limits: (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let (max_models, max_bytes) = limits;
        let violation = extent(|fact| match fact {
            CatalogFact::Array => js.is_array(&models),
            CatalogFact::RowsExceeded => self.exceeds(js.get_static(&models, "length")?, max_models.clone()),
            CatalogFact::BytesExceeded => self.exceeds(self.bytes(&models, INVALID_CATALOG)?, max_bytes.clone()),
        })?;
        if let Some(failure) = violation {
            let message = self.message("route \"", &[provider, js.string(failure.suffix())])?;
            return Err(self.error(message, INVALID_CATALOG, None)?);
        }
        let seen = js.new_instance("Set", &[])?;
        let hooks = self.hooks.clone();
        let row = js.function(move |[model, _, _]| {
            Metadata {
                js,
                hooks: hooks.clone(),
            }
            .catalog_row(&provider, &seen, model)
        })?;
        js.call(&models, "map", &[row])
    }

    fn exceeds(&self, value: J::Value, limit: J::Value) -> JsResult<J, bool> {
        Ok(compare(self.js, value, limit)? == Some(Ordering::Greater))
    }

    fn catalog_row(&self, provider: &J::Value, seen: &J::Value, model: J::Value) -> JsResult<J> {
        let js = self.js;
        let violation = entry(|fact| {
            Ok::<_, J::Error>(match fact {
                EntryFact::Owner => js.equal(&js.get_static(&model, "provider")?, provider),
                EntryFact::Id => self.valid_label(&model, "id")?,
                EntryFact::Label => self.valid_label(&model, "name")?,
                EntryFact::Seen => js.truthy(&js.call(seen, "has", &[js.get_static(&model, "id")?])?),
            })
        })?;
        if let Some(failure) = violation {
            let mut parts = vec![provider.clone(), js.string(failure.suffix())];
            if failure == Violation::Duplicate {
                parts.push(js.get_static(&model, "id")?);
                parts.push(js.string(Violation::DUPLICATE_END));
            }
            let message = self.message("route \"", &parts)?;
            return Err(self.error(message, INVALID_CATALOG, None)?);
        }
        js.call(seen, "add", &[js.get_static(&model, "id")?])?;
        js.global_call("structuredClone", &[model])
    }

    fn valid_label(&self, row: &J::Value, key: &'static str) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.type_of(&js.get_static(row, key)?) == Type::String && positive_length(js, &js.get_static(row, key)?)?)
    }

    pub(super) fn snapshot(&self, provider: J::Value, snapshot: J::Value, limits: (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let observed = || js.get_static(&snapshot, "observedAt");
        let current = || js.get_static(&snapshot, "provider");
        let invalid = decide(crate::runtime::decision_codes::SNAPSHOT, |fact| {
            if fact == 4 {
                return self.snapshot_state(&snapshot);
            }
            let valid = match fact {
                0 => js.type_of(&snapshot) == Type::Object,
                1 => js.equal(&js.opt_get_static(&current()?, "id")?, &provider),
                2 => js.type_of(&js.get_static(&current()?, "name")?) == Type::String,
                3 => positive_length(js, &js.get_static(&current()?, "name")?)?,
                5 => self.valid_label(&snapshot, "revision")?,
                6 => js.type_of(&observed()?) == Type::String,
                _ => js
                    .numeric(&js.call(&js.global_value("Date")?, "parse", &[observed()?])?)
                    .is_some_and(f64::is_finite),
            };
            Ok::<_, J::Error>(u32::from(valid))
        })?;
        if invalid != 0 {
            let message = self.message(
                "route \"",
                &[provider, js.string("\" returned an invalid catalog snapshot")],
            )?;
            return Err(self.error(message, INVALID_CATALOG, None)?);
        }
        let models = self.catalog(provider, js.get_static(&snapshot, "models")?, limits)?;
        let result = js.object()?;
        js.spread(
            &result,
            js.global_call("structuredClone", std::slice::from_ref(&snapshot))?,
        )?;
        let provider = js.object()?;
        js.spread(&provider, current()?)?;
        js.set(&result, "provider", &provider)?;
        js.set(&result, "models", &models)?;
        self.hook("deepFreeze", result)
    }

    fn snapshot_state(&self, snapshot: &J::Value) -> JsResult<J, u32> {
        let js = self.js;
        let state = js.get_static(snapshot, "state")?;
        let state = if js.type_of(&state) == Type::String {
            js.text(&state)
        } else {
            None
        };
        Ok(CatalogState::ordinal(state.as_deref()))
    }
}
