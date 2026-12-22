use super::{Journal, Js, JsResult, Scope};
use std::{cmp::Ordering, rc::Rc};

struct Candidate {
    name: String,
    ids: Vec<String>,
    bytes: f64,
    modified: f64,
    acknowledged: bool,
}

impl<J: Js> Journal<J> {
    pub(super) fn maintenance(self: &Rc<Self>, method: &'static str) -> JsResult<J> {
        self.enqueue(move |scope, state| state.maintain(scope, method))
    }

    async fn maintain(self: Rc<Self>, scope: Scope<J>, method: &str) -> JsResult<J> {
        let root = scope.wait_result(self.root()).await?;
        match method {
            "recover" => self.recover(&scope, &root).await,
            "cleanup" => {
                self.cleanup(&scope, &root, false).await?;
                Ok(self.js.undefined())
            }
            _ => self.stats(&scope, &root).await,
        }
    }

    async fn stats(&self, scope: &Scope<J>, root: &J::Value) -> JsResult<J> {
        let js = self.js;
        let files = self.files(scope, root).await?;
        let size = self.total(scope, root, (&files, false)).await?;
        let recovered = self.recover(scope, root).await?;
        let mut unacknowledged = 0;
        for record in self.records(&recovered)? {
            let id = self.record_id(&record)?;
            if !self.retained.borrow().is_acknowledged(&id) {
                unacknowledged += 1;
            }
        }
        let count = u32::try_from(files.len()).unwrap_or(u32::MAX);
        let result = js.record(&[
            ("segmentCount", js.number(f64::from(count))),
            ("retainedBytes", js.number(size)),
            ("unacknowledgedEvents", js.number(f64::from(unacknowledged))),
        ])?;
        let current = self.current_name();
        if let Some(name) = current {
            js.define(&result, "currentSegment", &js.string(&name))?;
        }
        self.freeze(result)
    }

    pub(super) async fn fits(&self, scope: &Scope<J>, root: &J::Value, length: f64) -> JsResult<J, bool> {
        let files = self.files(scope, root).await?;
        let max = self.number(&self.options, "maxRetainedBytes")?;
        Ok(self.total(scope, root, (&files, false)).await? + length <= max)
    }

    pub(super) async fn ensure_capacity(
        &self,
        scope: &Scope<J>,
        root: &J::Value,
        (incoming, critical): (f64, bool),
    ) -> JsResult<J, ()> {
        let files = self.files(scope, root).await?;
        let max = self.number(&self.options, "maxRetainedBytes")?;
        if self.total(scope, root, (&files, false)).await? + incoming <= max {
            return Ok(());
        }
        self.cleanup(scope, root, true).await?;
        if self.total(scope, root, (&files, true)).await? + incoming > max {
            let message = if critical {
                "journal capacity contains unacknowledged critical records"
            } else {
                "journal capacity is exhausted"
            };
            return Err(self.failure("io", message, None));
        }
        Ok(())
    }

    async fn files(&self, scope: &Scope<J>, root: &J::Value) -> JsResult<J, Vec<String>> {
        let files = self.effect(scope, "readdir", vec![root.clone()]).await?;
        Ok(self
            .js
            .elements(&files)?
            .iter()
            .filter_map(|name| self.js.text(name))
            .filter(|name| name.ends_with(".jsonl"))
            .collect())
    }

    async fn total(&self, scope: &Scope<J>, root: &J::Value, (files, optional): (&[String], bool)) -> JsResult<J, f64> {
        let mut total = 0.0;
        for name in files {
            match self.stat(scope, root, name).await {
                Ok(info) => total += self.number(&info, "size")?,
                Err(_) if optional => (),
                Err(error) => return Err(error),
            }
        }
        Ok(total)
    }

    fn current_name(&self) -> Option<String> {
        self.current.borrow().as_ref().map(|segment| segment.name.clone())
    }

    async fn stat(&self, scope: &Scope<J>, root: &J::Value, name: &str) -> JsResult<J> {
        let path = self.hook("join", &[root.clone(), self.js.string(name)])?;
        self.effect(scope, "stat", vec![path]).await
    }

    async fn candidates(&self, scope: &Scope<J>, root: &J::Value) -> JsResult<J, Vec<Candidate>> {
        let recovered = self.recover(scope, root).await?;
        let mut segments = Vec::<(String, Vec<String>)>::new();
        let mut indexes = std::collections::HashMap::new();
        for record in self.records(&recovered)? {
            let name = self.text(&record, "segment")?;
            let index = *indexes.entry(name.clone()).or_insert_with(|| {
                segments.push((name, Vec::new()));
                segments.len() - 1
            });
            if let Some((_, ids)) = segments.get_mut(index) {
                ids.push(self.record_id(&record)?);
            }
        }
        let mut candidates = Vec::new();
        for (name, ids) in segments {
            let info = self.stat(scope, root, &name).await?;
            let acknowledged = ids.iter().all(|id| self.retained.borrow().is_acknowledged(id));
            candidates.push(Candidate {
                name,
                ids,
                acknowledged,
                bytes: self.number(&info, "size")?,
                modified: self.number(&info, "mtimeMs")?,
            });
        }
        Ok(candidates)
    }

    pub(super) async fn cleanup(&self, scope: &Scope<J>, root: &J::Value, reclaim_current: bool) -> JsResult<J, ()> {
        let now = self.clock()?;
        let mut candidates = self.candidates(scope, root).await?;
        let current = self.current_name();
        if reclaim_current
            && let Some(candidate) = candidates.iter().find(|item| Some(&item.name) == current.as_ref())
            && self.should_delete(candidate, &now, 0.0)?
        {
            self.finish_segment(scope).await?;
        }
        let current = self.current_name();
        candidates.retain(|item| Some(&item.name) != current.as_ref());
        let current_bytes = self.current.borrow().as_ref().map_or(0.0, |segment| segment.bytes);
        let mut bytes = candidates
            .iter()
            .fold(current_bytes, |total, candidate| total + candidate.bytes);
        candidates.sort_by(|left, right| left.modified.partial_cmp(&right.modified).unwrap_or(Ordering::Equal));
        let mut removed = Vec::new();
        for candidate in candidates {
            if self.should_delete(&candidate, &now, bytes)? {
                let path = self.hook("join", &[root.clone(), self.js.string(&candidate.name)])?;
                self.effect(scope, "unlink", vec![path]).await?;
                bytes -= candidate.bytes;
                removed.extend(candidate.ids);
            }
        }
        if !removed.is_empty() {
            for id in removed {
                self.retained.borrow_mut().remove(&id);
                self.pending.borrow_mut().remove(&id);
            }
            self.persist_cursor(scope, root).await?;
        }
        if bytes > self.number(&self.options, "maxRetainedBytes")? {
            return Err(self.failure("io", "journal retention cap contains unacknowledged records", None));
        }
        Ok(())
    }

    fn should_delete(&self, candidate: &Candidate, now: &J::Value, retained: f64) -> JsResult<J, bool> {
        let js = self.js;
        let decision = self.policy(
            "journal.delete",
            js.record(&[
                ("acknowledged", js.boolean(candidate.acknowledged)),
                ("mtimeMs", js.number(candidate.modified)),
                ("now", now.clone()),
                ("retained", js.number(retained)),
                ("retentionMs", self.option("acknowledgedRetentionMs")?),
                ("maxRetainedBytes", self.option("maxRetainedBytes")?),
            ])?,
        )?;
        Ok(js.truthy(&decision))
    }
}
