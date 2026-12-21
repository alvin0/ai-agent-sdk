//! Operational delivery can commit adjacent frames in one positioned write.
//! Audit and reliable modes keep their per-record durability boundaries.
use super::{Journal, Js, JsResult, Scope, Stage, capture::Event};
use crate::observability::companion::advanced_journal::RetainedEvent;
use std::{collections::HashSet, rc::Rc};

impl<J: Js> Journal<J> {
    pub(super) fn can_group(&self, events: &[Rc<Event>]) -> bool {
        if events.len() < 2 || !self.uses_mode("operational") {
            return false;
        }
        let pending = self.pending.borrow();
        let mut ids = HashSet::with_capacity(events.len());
        events
            .iter()
            .all(|event| !pending.contains_key(&event.id) && ids.insert(&event.id))
    }

    pub(super) fn stage_group(self: &Rc<Self>, events: Vec<Rc<Event>>) -> JsResult<J> {
        self.check_failed()?;
        let events = Rc::new(events);
        let queued = Rc::clone(&events);
        let staged = self.enqueue(move |scope, state| state.write_group(scope, Rc::clone(&queued)))?;
        let token = Rc::new(());
        {
            let mut pending = self.pending.borrow_mut();
            for event in events.iter() {
                pending.insert(
                    event.id.clone(),
                    Stage {
                        token: Rc::clone(&token),
                        json: event.payload.clone(),
                        promise: staged.clone(),
                    },
                );
            }
        }
        let state = Rc::downgrade(self);
        let js = self.js;
        let failed = js.function(move |_| {
            let Some(state) = state.upgrade() else {
                return Ok(js.undefined());
            };
            for event in events.iter() {
                state.drop_stage(&event.id, &token);
            }
            Ok(js.undefined())
        })?;
        js.call(&staged, "catch", &[failed])?;
        Ok(staged)
    }

    async fn write_group(self: Rc<Self>, scope: Scope<J>, events: Rc<Vec<Rc<Event>>>) -> JsResult<J> {
        let root = scope.wait_result(self.root()).await?;
        self.check_failed()?;
        // Recheck identities after earlier writes and retention work have settled.
        let new = events
            .iter()
            .all(|event| self.retained.borrow().classify(&event.id, &event.hash) == RetainedEvent::New);
        if new && self.current.borrow().is_some() {
            let limit = self.number(&self.options, "maxSegmentBytes")?;
            let current = self.current.borrow().as_ref().map_or(0.0, |segment| segment.bytes);
            if let Some((lines, ends)) = frames(&events, current, limit)
                && self.fits(&scope, &root, byte_count(&lines)).await?
            {
                return self.append_group((&scope, &root), &events, (&lines, &ends)).await;
            }
        }
        // Retained duplicates, rotation and pressure require individual decisions.
        for event in events.iter() {
            self.write_record(&scope, &root, event).await?;
        }
        Ok(self.js.undefined())
    }

    async fn append_group(
        &self,
        (scope, root): (&Scope<J>, &J::Value),
        events: &[Rc<Event>],
        (lines, ends): (&str, &[usize]),
    ) -> JsResult<J> {
        let mut start = 0;
        let mut offset = 0;
        let mut previous = 0;
        for (index, end) in ends.iter().copied().enumerate() {
            let day = self.day();
            let same = day
                .as_ref()
                .is_ok_and(|day| self.current.borrow().as_ref().is_some_and(|s| &s.day == day));
            if !same {
                let prefix = events.get(start..index).unwrap_or_default();
                self.commit_frames(scope, prefix, lines.get(offset..previous).unwrap_or_default())
                    .await?;
                day?;
                self.finish_segment(scope).await?;
                self.open_segment(scope, root).await?;
                start = index;
                offset = previous;
            }
            previous = end;
        }
        self.commit_frames(
            scope,
            events.get(start..).unwrap_or_default(),
            lines.get(offset..).unwrap_or_default(),
        )
        .await?;
        Ok(self.js.undefined())
    }

    async fn commit_frames(&self, scope: &Scope<J>, events: &[Rc<Event>], lines: &str) -> JsResult<J, ()> {
        if events.is_empty() {
            return Ok(());
        }
        let length = byte_count(lines);
        self.append(scope, self.bytes(self.js.string(lines))?, length).await?;
        if let Some(current) = self.current.borrow_mut().as_mut() {
            current.bytes += length;
        }
        let mut retained = self.retained.borrow_mut();
        for event in events {
            retained.record(event.id.clone(), event.hash.clone());
            self.unsynced.set(self.unsynced.get() + 1);
            if event.critical {
                self.critical.set(self.critical.get() + 1);
            }
        }
        Ok(())
    }
}

fn byte_count(lines: &str) -> f64 {
    u32::try_from(lines.len()).map_or(f64::INFINITY, f64::from)
}

fn frames(events: &[Rc<Event>], current: f64, limit: f64) -> Option<(String, Vec<usize>)> {
    let mut lines = String::new();
    let mut ends = Vec::with_capacity(events.len());
    for event in events {
        lines.push_str(&event.line());
        if current + byte_count(&lines) > limit || lines.len() > 65 * 1024 * 1024 {
            return None;
        }
        ends.push(lines.len());
    }
    Some((lines, ends))
}
