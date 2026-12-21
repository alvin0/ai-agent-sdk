use super::{Journal, Js, JsResult, Scope, Segment, promise};
use std::rc::Rc;

impl<J: Js> Journal<J> {
    pub(super) async fn initialize(self: Rc<Self>, scope: Scope<J>, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let root = self.effect(&scope, "root", vec![input]).await?;
        self.load_cursor(&scope, &root).await?;
        let recovered = self.recover(&scope, &root).await?;
        for record in self.records(&recovered)? {
            let id = self.record_id(&record)?;
            let hash = self.policy("journal.checksum", js.get(&record, "payloadJson")?)?;
            let hash = js.text(&hash).unwrap_or_default();
            self.retained.borrow_mut().record(id, hash);
        }
        let stale = self.retained.borrow_mut().discard_stale_acknowledgments();
        if stale {
            self.persist_cursor(&scope, &root).await?;
        }
        self.open_segment(&scope, &root).await?;
        Ok(root)
    }

    pub(super) async fn recover(&self, scope: &Scope<J>, root: &J::Value) -> JsResult<J> {
        self.effect(scope, "recover", vec![root.clone()]).await
    }

    pub(super) fn records(&self, recovery: &J::Value) -> JsResult<J, Vec<J::Value>> {
        self.js.elements(&self.js.get(recovery, "records")?)
    }

    pub(super) fn record_id(&self, record: &J::Value) -> JsResult<J, String> {
        self.text(&self.js.get(record, "event")?, "eventId")
    }

    async fn load_cursor(&self, scope: &Scope<J>, root: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let path = self.hook("join", &[root.clone(), js.string("cursor.json")])?;
        let read = async {
            let info = self.effect(scope, "lstat", vec![path.clone()]).await?;
            if !js.truthy(&js.call(&info, "isFile", &[])?)
                || js.truthy(&js.call(&info, "isSymbolicLink", &[])?)
                || self.number(&info, "size")? > 64.0 * 1024.0 * 1024.0
            {
                return Err(js.error("Error", "unsafe cursor"));
            }
            self.effect(scope, "readFile", vec![path, js.string("utf8")]).await
        };
        let raw = match read.await {
            Ok(raw) => raw,
            Err(error) => {
                let cause = js.caught(error)?;
                if js.type_of(&cause) == super::Type::Object && js.equal(&js.get(&cause, "code")?, &js.string("ENOENT"))
                {
                    return Ok(());
                }
                return Err(self.failure("io", "journal cursor read failed", Some(cause)));
            }
        };
        let decode = || {
            let cursor = js.parse(raw)?;
            if !js.truthy(&self.policy("journal.cursor", cursor.clone())?) {
                return Err(js.error("Error", "invalid cursor"));
            }
            self.event_ids(&js.get(&cursor, "acknowledgedEventIds")?)
        };
        match decode() {
            Ok(ids) => self.retained.borrow_mut().restore_cursor(ids),
            Err(error) => return Err(self.failure("corrupt", "journal cursor is corrupt", Some(js.caught(error)?))),
        }
        Ok(())
    }

    pub(super) async fn persist_cursor(&self, scope: &Scope<J>, root: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let encoded = self.retained.borrow().cursor().to_string();
        let cursor = js.parse(js.string(&encoded))?;
        let encoded = self.bytes(js.stringify(cursor.clone())?)?;
        if self.number(&encoded, "length")? > 64.0 * 1024.0 * 1024.0 {
            return Err(self.failure("io", "journal cursor exceeds its persistence bound", None));
        }
        self.effect(
            scope,
            "atomicWrite",
            vec![root.clone(), js.string("cursor.json"), cursor],
        )
        .await?;
        Ok(())
    }

    pub(super) async fn append(&self, scope: &Scope<J>, buffer: J::Value, length: f64) -> JsResult<J, ()> {
        let js = self.js;
        let current = self
            .current
            .borrow()
            .as_ref()
            .map(|segment| (segment.handle.clone(), segment.bytes));
        let Some((handle, bytes)) = current else {
            return Err(self.failure("io", "journal segment was not opened", None));
        };
        let Err(write_error) = self.write_all(scope, (&handle, bytes), (buffer, length)).await else {
            return Ok(());
        };
        let rollback = async {
            self.effect_on(scope, (&handle, "truncate"), vec![js.number(bytes)])
                .await?;
            self.effect_on(scope, (&handle, "datasync"), vec![]).await
        };
        if let Err(error) = rollback.await {
            let failure = self.failure("io", "journal append rollback failed", Some(js.caught(error)?));
            let failure = js.caught(failure)?;
            self.failed.replace(Some(failure.clone()));
            return Err(js.throw(failure));
        }
        Err(write_error)
    }

    async fn write_all(
        &self,
        scope: &Scope<J>,
        (handle, bytes): (&J::Value, f64),
        (buffer, length): (J::Value, f64),
    ) -> JsResult<J, ()> {
        let js = self.js;
        let mut offset = 0.0;
        while offset < length {
            let result = self
                .effect_on(
                    scope,
                    (handle, "write"),
                    vec![
                        buffer.clone(),
                        js.number(offset),
                        js.number(length - offset),
                        js.number(bytes + offset),
                    ],
                )
                .await?;
            let written = self.number(&result, "bytesWritten")?;
            if written == 0.0 {
                return Err(self.failure("io", "journal append made no progress", None));
            }
            offset += written;
        }
        Ok(())
    }

    // We already own the storage effect here. Call the supplied JS
    // function with its receiver, preserving thrown values and call order.
    fn user_value(&self, callback: &str) -> JsResult<J> {
        self.js.call(&self.options, callback, &[])
    }

    pub(super) fn day(&self) -> JsResult<J, String> {
        let js = self.js;
        let now = self.user_value("now")?;
        let date = js.call(&now, "toISOString", &[])?;
        Ok(js.text(&date).unwrap_or_default().chars().take(10).collect())
    }

    pub(super) fn clock(&self) -> JsResult<J> {
        let now = self.user_value("now")?;
        self.js.call(&now, "getTime", &[])
    }

    pub(super) async fn open_segment(&self, scope: &Scope<J>, root: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let day = self.day()?;
        let id = self.user_value("segmentId")?;
        let safe = self.policy("journal.segmentId", id)?;
        let id = js.text(&safe).unwrap_or_default();
        let pid = self.text(&self.hooks, "processId")?;
        let name = format!("{day}-{pid}-{id}.jsonl");
        let handle = self
            .effect(
                scope,
                "open",
                vec![root.clone(), js.string(&name), js.string("positioned")],
            )
            .await?;
        self.current.replace(Some(Segment {
            name,
            day,
            handle,
            bytes: 0.0,
        }));
        Ok(())
    }

    pub(super) async fn rotate(&self, scope: &Scope<J>, root: &J::Value, incoming: f64) -> JsResult<J, ()> {
        let js = self.js;
        let current = self
            .current
            .borrow()
            .as_ref()
            .map(|segment| (segment.day.clone(), segment.bytes));
        if let Some((day, bytes)) = current {
            let rotation = self.policy(
                "journal.rotate",
                js.record(&[
                    ("currentDay", js.string(&day)),
                    ("day", js.string(&self.day()?)),
                    ("bytes", js.number(bytes)),
                    ("incomingBytes", js.number(incoming)),
                    ("maxSegmentBytes", self.option("maxSegmentBytes")?),
                ])?,
            )?;
            if !js.truthy(&rotation) {
                return Ok(());
            }
            self.finish_segment(scope).await?;
        }
        self.open_segment(scope, root).await
    }

    pub(super) async fn finish_segment(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        self.sync(scope).await?;
        let handle = self.current.borrow().as_ref().map(|segment| segment.handle.clone());
        if let Some(handle) = handle {
            self.effect_on(scope, (&handle, "close"), vec![]).await?;
            self.current.take();
        }
        Ok(())
    }

    pub(super) async fn sync(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        if self.unsynced.get() == 0 {
            return Ok(());
        }
        let handle = self.current.borrow().as_ref().map(|segment| segment.handle.clone());
        if let Some(handle) = handle {
            self.effect_on(scope, (&handle, "datasync"), vec![]).await?;
            self.unsynced.set(0);
            self.critical.set(0);
        }
        Ok(())
    }

    pub(super) async fn sync_task(self: Rc<Self>, scope: Scope<J>) -> JsResult<J> {
        self.sync(&scope).await?;
        Ok(self.js.undefined())
    }

    fn clear_timer(&self) -> JsResult<J, ()> {
        if let Some(timer) = self.timer.take() {
            self.js.clear_timer(timer)?;
        }
        Ok(())
    }

    pub(super) fn schedule_sync(self: &Rc<Self>) -> JsResult<J, ()> {
        let js = self.js;
        let choice = self.policy(
            "journal.sync",
            js.record(&[
                ("unsyncedCritical", js.number(f64::from(self.critical.get()))),
                ("syncRecordCount", self.option("syncRecordCount")?),
                ("scheduled", js.boolean(self.timer.borrow().is_some())),
            ])?,
        )?;
        match js.text(&choice).as_deref() {
            Some("immediate") => {
                self.clear_timer()?;
                self.enqueue(|scope, state| state.sync_task(scope))?;
            }
            Some("timer") => {
                let state = Rc::clone(self);
                let sync = js.function(move |_| {
                    state.timer.take();
                    state.enqueue(|scope, state| state.sync_task(scope))?;
                    Ok(js.undefined())
                })?;
                let interval = self.number(&self.options, "syncIntervalMs")?;
                let timer = js.timer(interval, &sync)?;
                js.opt_call(&timer, "unref", &[])?;
                self.timer.replace(Some(timer));
            }
            _ => (),
        }
        Ok(())
    }

    pub(super) fn shutdown(self: &Rc<Self>) -> JsResult<J> {
        if let Some(pending) = self.shutdown.borrow().clone() {
            return Ok(pending);
        }
        let js = self.js;
        self.closing.set(true);
        self.clear_timer()?;
        let writes = self
            .pending
            .borrow()
            .values()
            .map(|entry| entry.promise.clone())
            .collect::<Vec<_>>();
        let pending = js.call(&js.global_value("Promise")?, "allSettled", &[js.array(&writes)?])?;
        let state = Rc::clone(self);
        let done = promise(js, |scope| async move {
            scope.wait_result(Ok(pending)).await?;
            scope
                .wait_result(state.enqueue(|scope, state| state.close(scope)))
                .await
        })?;
        self.shutdown.replace(Some(done.clone()));
        Ok(done)
    }

    async fn close(self: Rc<Self>, scope: Scope<J>) -> JsResult<J> {
        let synced = self.sync(&scope).await;
        self.clear_timer()?;
        let current = self.current.take();
        self.pending.borrow_mut().clear();
        if let Some(segment) = current {
            self.effect_on(&scope, (&segment.handle, "close"), vec![]).await?;
        }
        synced?;
        Ok(self.js.undefined())
    }
}
