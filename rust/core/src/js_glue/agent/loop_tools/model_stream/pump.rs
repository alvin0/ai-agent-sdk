use super::{Js, JsResult, ReadRace, Scope, Tools};
use crate::js_glue::agent::stream_validation::validate_chunk;
use crate::protocol::{Admission, ChunkKind, StreamAdmission};

struct Pump<J: Js> {
    round: Tools<J>,
    admission: StreamAdmission,
    ids: Option<J::Value>,
    events_limit: f64,
    serialized_bytes: J::Value,
    iterator: J::Value,
    assembler: J::Value,
}

impl<J: Js> Tools<J> {
    pub(super) async fn pump_stream(&self, scope: &Scope<J>, effect: J::Value) -> JsResult<J> {
        let js = self.js;
        let limits = self.get("limits")?;
        let events = js
            .numeric(&js.get_static(&limits, "maxStreamEvents")?)
            .unwrap_or(f64::INFINITY);
        let bytes = js
            .numeric(&js.get_static(&limits, "maxResponseBytes")?)
            .unwrap_or_default();
        let signal = js.combine_abort_signals(&[self.get("signal")?, effect])?;
        let constructor = js.get_object_static(&self.hooks, "StreamAbortError")?;
        let race = ReadRace::new(
            js,
            signal,
            constructor.clone(),
            js.get_object_static(&self.hooks, "settleModelRead")?,
        )?;
        let result = self.pump(scope, &race, (events, bytes)).await;
        race.dispose()?;
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                let value = js.caught(error)?;
                if !js.is_instance(&value, &constructor)? {
                    return Err(js.throw(value));
                }
                let cause = js.get_static(&value, "cause")?;
                let message = self.hook("messageOf", &[if js.nullish(&cause) { value } else { cause }])?;
                js.record_static(&[("interrupted", message)])
            }
        }
    }

    async fn pump(&self, scope: &Scope<J>, race: &ReadRace<J>, (events, bytes): (f64, f64)) -> JsResult<J> {
        let js = self.js;
        let mut pump = Pump {
            round: self.clone(),
            admission: StreamAdmission::new(events, bytes),
            ids: None,
            events_limit: events,
            serialized_bytes: js.get_object_static(&self.hooks, "serializedBytes")?,
            iterator: self.get("iterator")?,
            assembler: self.get("assembler")?,
        };
        pump.run(scope, race).await
    }

    fn begin_read(&self) -> JsResult<J, ()> {
        let js = self.js;
        let now = js.call_static(&js.global_value("performance")?, "now", &[])?;
        self.set("idleSince", &now)?;
        let wake = self.get("wakeIdle")?;
        if !js.nullish(&wake) {
            js.invoke(&wake, &js.undefined(), &[])?;
        }
        Ok(())
    }
}

impl<J: Js> Pump<J> {
    async fn run(&mut self, scope: &Scope<J>, race: &ReadRace<J>) -> JsResult<J> {
        let js = self.round.js;
        loop {
            let next = self.read(scope, race).await?;
            if js.equal(&js.get_static(&next, "done")?, &js.boolean(true)) {
                return Ok(js.null());
            }
            let chunk = js.get_static(&next, "value")?;
            if let Some(failure) = self.admit(&chunk)? {
                return Ok(failure);
            }
            js.call_static(&self.assembler, "push", std::slice::from_ref(&chunk))?;
            if self.visible(&chunk)? {
                let event = self.round.publish_chunk(chunk)?;
                scope.wait_result(Ok(event)).await?;
            }
        }
    }

    async fn read(&self, scope: &Scope<J>, race: &ReadRace<J>) -> JsResult<J> {
        let js = self.round.js;
        self.round.begin_read()?;
        let result = match js.call_static(&self.iterator, "next", &[]) {
            Ok(pending) => scope.wait_result(race.next(pending)).await,
            Err(error) => Err(error),
        };
        self.round.set("idleSince", &js.undefined())?;
        result
    }

    fn admit(&mut self, chunk: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.round.js;
        if let Err(error) = validate_chunk(js, chunk.clone(), self.events_limit) {
            return self.rejected("invalid", error).map(Some);
        }
        let bytes = match js.invoke(&self.serialized_bytes, &self.round.hooks, std::slice::from_ref(chunk)) {
            Ok(bytes) => js.numeric(&bytes).unwrap_or_default(),
            Err(error) => return self.rejected("unserializable", error).map(Some),
        };
        let rejection = self.admission.check(bytes);
        if rejection == Admission::Publish {
            Ok(None)
        } else {
            js.record_static(&[("rejection", js.number(f64::from(rejection as u32)))])
                .map(Some)
        }
    }

    fn rejected(&self, field: &str, error: J::Error) -> JsResult<J> {
        let js = self.round.js;
        js.record(&[(field, self.round.hook("messageOf", &[js.caught(error)?])?)])
    }

    fn visible(&mut self, chunk: &J::Value) -> JsResult<J, bool> {
        let js = self.round.js;
        match js.text(&js.get_static(chunk, "type")?).as_deref() {
            Some("text-delta" | "reasoning-delta" | "tool-call-delta") => {
                return self.visible_delta(chunk);
            }
            Some("block-end") => self.close(js.get_static(chunk, "index")?)?,
            Some("finish") => {
                self.admission.observe(ChunkKind::Finish, None);
            }
            _ => {}
        }
        Ok(true)
    }

    fn visible_delta(&mut self, chunk: &J::Value) -> JsResult<J, bool> {
        let Some(ids) = &self.ids else {
            return Ok(true);
        };
        let js = self.round.js;
        let index = js.get_static(chunk, "index")?;
        let key = js.call_static(ids, "get", &[index])?;
        Ok(!js
            .numeric(&key)
            .is_some_and(|key| self.admission.observe(ChunkKind::BlockDelta, Some(key)) == Admission::Suppress))
    }

    fn close(&mut self, index: J::Value) -> JsResult<J, ()> {
        let js = self.round.js;
        if self.ids.is_none() {
            self.ids = Some(js.new_instance("Map", &[])?);
        }
        let Some(ids) = &self.ids else {
            return Ok(());
        };
        let key = js.call_static(ids, "get", std::slice::from_ref(&index))?;
        let key = if js.is_undefined(&key) {
            let size = js.get_static(ids, "size")?;
            js.call_static(ids, "set", &[index, size.clone()])?;
            size
        } else {
            key
        };
        self.admission.observe(ChunkKind::BlockEnd, js.numeric(&key));
        Ok(())
    }
}
