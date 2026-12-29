//! Ordered reads required by the standalone validatePreDispatch API.
use super::{Js, JsResult};
use crate::embedding::{
    engine::{
        EmbeddingError, Purpose,
        admission::{self, Facts},
    },
    errors,
    request::{CapabilityFact, token_limit_applies},
};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let mut source = Source {
        js,
        request: js.get(args, "1")?,
        prepared: js.get(args, "2")?,
        hooks: js.get(args, "3")?,
        dimensions: js.undefined(),
        width: js.undefined(),
        indexes: js.undefined(),
    };
    if let Err(error) = admission::inspect(&mut source)? {
        return source.raise(&error);
    }
    if let Some(limit) = source.limit()?.filter(|value| token_limit_applies(*value)) {
        let indexes = source.scan(source.prepared.clone(), move |tokens| {
            admission::oversized(limit, tokens)
        })?;
        if let Err(error) = admission::lengths(limit, indexes) {
            return source.raise(&error);
        }
    }
    Ok(js.undefined())
}

struct Source<J: Js> {
    js: J,
    request: J::Value,
    prepared: J::Value,
    hooks: J::Value,
    dimensions: J::Value,
    width: J::Value,
    indexes: J::Value,
}

impl<J: Js> Source<J> {
    fn model(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.js.get(&self.prepared, "model")?, key)
    }

    fn limit(&self) -> JsResult<J, Option<f64>> {
        let js = self.js;
        let capability = self.model("maxInputTokens")?;
        if js.equal(&js.get(&capability, "state")?, &js.string("supported")) {
            return Ok(js.numeric(&js.get(&capability, "value")?));
        }
        Ok(None)
    }

    // Keep raw indexes for EmbeddingError's observable validation of caller-supplied fields.
    fn scan(&mut self, prepared: J::Value, test: impl Fn(f64) -> bool + 'static) -> JsResult<J, Vec<u32>> {
        let js = self.js;
        let rejects = js.function(move |[fact, _, _]| Ok(js.boolean(js.numeric(&fact).is_some_and(&test))))?;
        let items = js.get(&self.request, "items")?;
        self.indexes = js.call(&self.hooks, "scanItems", &[items, rejects, prepared])?;
        let count = js.numeric(&js.get(&self.indexes, "length")?).unwrap_or_default();
        let length = crate::embedding::engine::number(count).map_err(|_| js.error("Error", "Invalid scan length"))?;
        Ok((0..length).collect())
    }

    fn raise(&self, error: &EmbeddingError) -> JsResult<J> {
        let js = self.js;
        let facts = js.record(&[("provider", self.model("provider")?), ("model", self.model("id")?)])?;
        if !error.item_indexes().is_empty() {
            js.define(&facts, "itemIndexes", &self.indexes)?;
        }
        if let EmbeddingError::Limit(issue) = error
            && let Some(limit) = issue.limit
        {
            js.define(&facts, "limit", &js.number(limit))?;
        }
        if error.code() == errors::SPACE_INCOMPATIBLE {
            js.define(&facts, "space", &js.get(&self.prepared, "spaceId")?)?;
        }
        let error = js.construct(
            &js.get(&self.hooks, "EmbeddingError")?,
            &[js.string(&error.to_string()), js.string(error.code()), facts],
        )?;
        Err(js.throw(error))
    }
}

impl<J: Js> Facts for Source<J> {
    type Error = J::Error;

    fn purpose(&self) -> JsResult<J, Option<Purpose>> {
        Ok(self
            .js
            .text(&self.js.get(&self.request, "purpose")?)
            .as_deref()
            .and_then(Purpose::parse))
    }

    fn empty(&self) -> JsResult<J, bool> {
        let items = self.js.get(&self.request, "items")?;
        Ok(self.js.numeric(&self.js.get(&items, "length")?) == Some(0.0))
    }

    fn empty_items(&mut self) -> JsResult<J, Vec<u32>> {
        self.scan(self.js.undefined(), |length| length == 0.0)
    }

    fn width(&mut self) -> JsResult<J, Option<f64>> {
        let js = self.js;
        self.dimensions = js.get(&self.request, "dimensions")?;
        Ok((!js.is_undefined(&self.dimensions)).then(|| js.numeric(&self.dimensions).unwrap_or(f64::NAN)))
    }

    fn capability(&mut self, query: CapabilityFact) -> JsResult<J, bool> {
        let js = self.js;
        Ok(match query {
            CapabilityFact::WidthDeclared => {
                self.width = self.model("dimensions")?;
                js.equal(&js.get(&self.width, "state")?, &js.string("supported"))
            }
            CapabilityFact::WidthAccepted => js.truthy(&js.call(
                &js.get(&self.width, "value")?,
                "includes",
                std::slice::from_ref(&self.dimensions),
            )?),
            CapabilityFact::AllowsTruncation => js.equal(&js.get(&self.request, "truncation")?, &js.string("allow")),
            CapabilityFact::TruncationUnsupported => js.equal(
                &js.opt_get(&js.get(&self.request, "truncationSupport")?, "state")?,
                &js.string("unsupported"),
            ),
        })
    }

    fn compatible(&self) -> JsResult<J, bool> {
        let js = self.js;
        let space = js.get(&self.request, "expectedSpace")?;
        let profile = js.get(&self.request, "expectedProfile")?;
        if !js.is_undefined(&profile) {
            let profiles = [profile, js.get(&self.prepared, "profile")?];
            return Ok(js.truthy(&super::embedding_facade::space(js, &profiles, "embeddingSpaces")?));
        }
        Ok(js.is_undefined(&space)
            || js.truthy(&super::embedding_facade::same_space(
                js,
                &space,
                &js.get(&self.prepared, "spaceId")?,
            )?))
    }
}
