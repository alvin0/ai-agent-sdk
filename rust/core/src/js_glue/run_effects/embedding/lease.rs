//! One call owns the live vector handles. The scheduler issues all indexes.
//! Never store a current batch on the lease: concurrent dispatches settle out of order.
use super::{Js, JsResult};
use crate::js_glue::promise::Scope;

struct Lease<'a, J: Js> {
    js: J,
    decoder: &'a J::Value,
    ports: &'a J::Value,
}
impl<J: Js> Lease<'_, J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(self.ports, key)
    }
    fn call(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        super::super::live::invoke(js, (self.decoder, self.ports), key, args)
    }
    fn receipt(&self, key: &str, values: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let mut args = vec![js.string("embedding"), js.string(key)];
        args.extend_from_slice(values);
        super::dispatch(js, &js.array(&args)?)
    }
    fn request(&self, items: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut fields = vec![
            ("provider", self.get("provider")?),
            ("model", self.get("model")?),
            ("purpose", self.get("purpose")?),
            ("items", items),
            ("truncation", self.get("truncation")?),
        ];
        let dimensions = self.get("dimensions")?;
        if !js.is_undefined(&dimensions) {
            fields.push(("dimensions", dimensions));
        }
        js.record_static(&fields)
    }
    fn configure(&self) -> JsResult<J> {
        let js = self.js;
        let prepared = self.get("prepared")?;
        let context = js.get_static(&self.get("observer")?, "context")?;
        let mut fields = vec![("signal", self.get("signal")?)];
        let policy = self.get("retryPolicy")?;
        if !js.is_undefined(&policy) {
            fields.push(("policy", policy));
        }
        if !js.is_undefined(&context) {
            fields.push(("context", context));
        }
        let dispatch = self.call(
            "embeddingRetryDispatcher",
            &[prepared.clone(), js.record_static(&fields)?],
        )?;
        js.set_static(self.ports, "dispatch", &dispatch)?;
        super::limits(js, &js.get_static(&prepared, "limits")?, self.get("estimateTokens")?)
    }
    async fn prepare(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let mut fields = Vec::new();
        for (source, target) in [("dimensions", "dimensions"), ("batchLimits", "limits")] {
            let value = self.get(source)?;
            if !js.is_undefined(&value) {
                fields.push((target, value));
            }
        }
        let call = scope
            .wait_result(self.call(
                "prepareEmbeddingCall",
                &[
                    self.get("provider")?,
                    self.get("model")?,
                    js.record_static(&fields)?,
                    self.get("signal")?,
                    js.get_static(&self.get("observer")?, "context")?,
                ],
            ))
            .await?;
        self.bind_call(call)
    }
    fn bind_call(&self, call: J::Value) -> JsResult<J> {
        let js = self.js;
        let get = |k| js.get_static(&call, k);
        let model = get("model")?;
        let profile = get("profile")?;
        let space = get("spaceId")?;
        let limits = get("limits")?;
        let embed = get("embedBatch")?;
        let limits = js.record_static(
            &["maxItems", "maxTokens", "maxBytes", "estimateTokens"]
                .map(|k| js.get_static(&limits, k).map(|v| (k, v)))
                .into_iter()
                .collect::<JsResult<J, Vec<_>>>()?,
        )?;
        let prepared = js.record_static(&[
            ("model", model),
            ("profile", profile),
            ("spaceId", space.clone()),
            ("limits", limits),
            ("embedBatch", self.call("batchCallback", &[embed, call])?),
        ])?;
        js.set_static(self.ports, "prepared", &prepared)?;
        super::identity(js, self.ports)?;
        js.set_static(self.ports, "spaceId", &space)?;
        let items = self.get("items")?;
        let request = self.request(items.clone())?;
        let expected = self.get("expected")?;
        if !js.is_undefined(&expected) {
            js.set_static(&request, "expectedSpace", &expected)?;
        }
        self.call("validatePreDispatch", &[request, prepared])?;
        let count = js.get_static(&items, "length")?;
        let packet = js.record_static(&[
            ("vectorRuns", js.boolean(true)),
            ("cacheSummary", js.boolean(true)),
            ("inputCount", count.clone()),
            ("pendingCount", count),
            ("concurrency", self.get("concurrency")?),
            ("cachedIndexes", js.array(&[])?),
        ])?;
        if js.is_undefined(&self.get("cache")?) {
            js.spread(&packet, self.configure()?)?;
        } else {
            js.set_static(&packet, "cache", &js.boolean(true))?;
            js.set_static(&packet, "configure", &js.boolean(true))?;
        }
        Ok(packet)
    }
    fn at(&self, array: J::Value, index: J::Value) -> JsResult<J> {
        self.js
            .call_static(&self.js.global_value("Reflect")?, "get", &[array, index])
    }
    async fn read(&self, scope: &Scope<J>, index: J::Value) -> JsResult<J> {
        let js = self.js;
        let item = self.at(self.get("items")?, index)?;
        let cache = self.get("cache")?;
        let profile = js.get_static(&self.get("prepared")?, "profile")?;
        let input = js.record_static(&[
            ("scope", js.get_static(&cache, "scope")?),
            ("profile", profile.clone()),
            ("purpose", self.get("purpose")?),
            ("contentParts", js.get_static(&item, "contentParts")?),
        ])?;
        let key = scope.wait_result(self.call("embeddingCacheKey", &[input])).await?;
        let entry = scope
            .wait_result(self.call(
                "readEmbeddingCacheEntry",
                &[
                    cache,
                    key.clone(),
                    self.get("spaceId")?,
                    js.get_static(&profile, "dimensions")?,
                ],
            ))
            .await?;
        self.receipt(
            "cacheEntry",
            &[js.record_static(&[
                ("entry", entry),
                ("keys", self.get("keys")?),
                ("key", key),
                ("cached", self.get("cached")?),
                ("index", js.get_static(&item, "index")?),
            ])?],
        )
    }
    async fn dispatch(&self, scope: &Scope<J>, plan: &J::Value) -> JsResult<J> {
        let js = self.js;
        let get = |key| js.get_static(plan, key);
        let items = js.call_static(&self.get("pending")?, "slice", &[get("start")?, get("end")?])?;
        let input = self.request(items.clone())?;
        js.set_static(&input, "signal", &self.get("signal")?)?;
        let index = get("batchIndex")?;
        let mut fields = vec![
            ("batchIndex", index.clone()),
            ("itemCount", js.get_static(&items, "length")?),
            ("byteCount", get("bytes")?),
            (
                "estimatedTokens",
                js.invoke(&js.global_value("Number")?, &js.undefined(), &[get("estimatedTokens")?])?,
            ),
        ];
        let dimensions = self.get("dimensions")?;
        if !js.is_undefined(&dimensions) {
            fields.push(("dimensions", dimensions));
        }
        let observation = js.call_static(&self.get("observer")?, "beginBatch", &[js.record_static(&fields)?])?;
        let context = js.get_static(&observation, "context")?;
        let mut ended = false;
        let result = async {
            let outcome = scope
                .wait_result(self.call("dispatch", &[index.clone(), input.clone(), context]))
                .await?;
            let mut fields = vec![
                ("index", index),
                ("input", input),
                ("outcome", outcome),
                ("observation", observation.clone()),
            ];
            for key in [
                "attempts",
                "validateBatchResult",
                "truncation",
                "truncationWarnings",
                "batches",
                "cache",
                "writes",
            ] {
                fields.push((key, self.get(key)?));
            }
            super::batch(js, &js.record_static(&fields)?, &mut ended)
        }
        .await;
        self.finish(&observation, result, ended)
    }
    fn finish(&self, observation: &J::Value, result: JsResult<J>, ended: bool) -> JsResult<J> {
        match result {
            Err(error) if !ended => {
                let reason = self.js.caught(error)?;
                self.receipt(
                    "batchFailed",
                    &[observation.clone(), reason.clone(), self.get("normalizeModelFailure")?],
                )?;
                Err(self.js.throw(reason))
            }
            result => result,
        }
    }
    async fn write(&self, scope: &Scope<J>, plan: &J::Value) -> JsResult<J> {
        let js = self.js;
        let entry = js.call_static(&self.get("writes")?, "get", &[js.get_static(plan, "0")?])?;
        let result = async {
            let vector = self.at(js.get_static(&entry, "vectors")?, js.get_static(plan, "1")?)?;
            let write = self.receipt(
                "write",
                &[js.record_static(&[
                    ("vector", vector),
                    ("keys", self.get("keys")?),
                    ("cache", self.get("cache")?),
                    ("prepared", self.get("prepared")?),
                    ("writeEmbeddingCacheEntry", self.get("writeEmbeddingCacheEntry")?),
                ])?],
            )?;
            if !js.is_undefined(&write) {
                scope.wait_result(Ok(write)).await?;
            }
            Ok(js.undefined())
        }
        .await;
        self.finish(&js.get_static(&entry, "observation")?, result, false)
    }
}

pub(in crate::js_glue) async fn resume<J: Js>(
    js: J,
    scope: &Scope<J>,
    (decoder, ports): (&J::Value, &J::Value),
    (key, value): (J::Value, J::Value),
) -> JsResult<J> {
    let lease = Lease { js, decoder, ports };
    let get = |key| lease.get(key);
    let result = match js.text(&key).as_deref() {
        Some("prepare") => lease.prepare(scope).await,
        Some("configure") => lease.configure(),
        Some("cacheRead") => lease.read(scope, value).await,
        Some("partition") => {
            let items = get("items")?;
            let pending = js
                .elements(&js.get_static(&value, "indexes")?)?
                .into_iter()
                .map(|i| lease.at(items.clone(), i))
                .collect::<JsResult<J, Vec<_>>>()?;
            js.set_static(ports, "pending", &js.array(&pending)?)?;
            js.set_static(ports, "cacheHits", &js.get_static(&value, "hits")?)?;
            Ok(js.undefined())
        }
        Some("embedBatch") => lease.dispatch(scope, &value).await,
        Some("cacheWrite") => lease.write(scope, &value).await,
        Some("measure") => lease.receipt(
            "measurement",
            &[
                lease.at(get("pending")?, value)?,
                js.get_static(&js.get_static(&get("prepared")?, "limits")?, "estimateTokens")?,
                get("encoder")?,
            ],
        ),
        Some("measureDefault") => lease.call(
            "measureEmbeddingBytes",
            &[
                get("pending")?,
                js.get_static(&value, "0")?,
                js.get_static(&value, "1")?,
            ],
        ),
        Some("completeBatch") => lease
            .receipt("complete", &[get("writes")?, value])
            .map(|_| js.undefined()),
        Some("usage") => lease.receipt("usage", &[value, get("batches")?]),
        _ => Err(js.error("TypeError", "Unknown embedding lease request")),
    };
    scope.wait_result(result).await
}
