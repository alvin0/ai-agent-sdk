use super::{Job, Js, JsResult, clone_iterable, promise};

impl<J: Js> Job<J> {
    // Logical embedding admission already owns the first lease. A failure
    // resumes the same job, without replaying a dispatch or sampling jitter.
    pub(in crate::js_glue::composition::embedding_retry) fn first(mut self) -> JsResult<J> {
        let js = self.js;
        let context = self.observe()?;
        let pending = js.call_static(&self.retry.dispatcher, "embedBatch", &[self.request.clone(), context]);
        promise(js, move |scope| async move {
            let result = match pending {
                Ok(value) => scope.wait_result(Ok(value)).await,
                Err(error) => Err(error),
            };
            match result {
                Ok(reply) => self.first_success(reply),
                Err(error) => {
                    self.first_failure = Some(js.caught(error)?);
                    let retry = self.retry.clone();
                    retry.run(self, false)
                }
            }
        })
    }

    fn first_success(&self, reply: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = js.record_static(&[
            ("phase", js.string("succeeded")),
            ("vectors", js.get_static(&reply, "vectors")?),
        ])?;
        let record = js.record_static(&[
            ("attempt", js.number(1.0)),
            ("outcome", js.string("success")),
            ("dispatch", self.dispatch_state("sent")),
        ])?;
        let mut fields = vec![
            ("batchIndex", self.batch.clone()),
            ("itemIndexes", self.indexes.clone()),
            ("attempts", js.number(1.0)),
            ("attemptRecords", js.array(&[record])?),
            ("state", state),
        ];
        for key in ["usage", "providerRequestId"] {
            if !js.is_undefined(&js.get_static(&reply, key)?) {
                fields.push((key, js.get_static(&reply, key)?));
            }
        }
        let warnings = js.get_static(&reply, "warnings")?;
        let warnings = if js.nullish(&warnings) {
            js.array(&[])?
        } else {
            clone_iterable(js, &warnings)?
        };
        fields.push(("warnings", warnings));
        js.record_static(&fields)
    }
}
