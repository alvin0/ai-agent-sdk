mod images;
mod initial;
pub(super) mod linked;
mod shared;
mod transaction;

use super::{Js, JsResult, callback::bind_methods, executor_codec::effect_id, history_journal::Journals};
use crate::history::journal::Journal;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone)]
struct History<J: Js> {
    js: J,
    state: J::Value,
    api: J::Value,
    journal: Rc<RefCell<Journal>>,
}

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.get_static(args, "0")?;
    let api = js.get_static(args, "1")?;
    if js.equal(&action, &js.string("open")) {
        return initial::open(js, &api, js.read_slots(args, ["2", "3", "4", "5"])?);
    }
    if js.equal(&action, &js.string("share")) {
        return shared::share(js, &api, args);
    }
    if js.equal(&action, &js.string("captureFirst")) {
        return initial::capture(js, &api, js.get_static(args, "2")?);
    }
    if js.equal(&action, &js.string("replay")) {
        return replay(js, &api, &js.get_static(args, "2")?);
    }
    if js.equal(&action, &js.string("restore")) {
        return transaction::restore(js, &api, args);
    }
    Err(js.error("TypeError", "Unknown history host operation"))
}

/// Project the replay words of a caller's rows, after `prefix` plain messages
/// numbered from one. The reply holds the positions of the visible rows. Words
/// are `f64` and positions `u32`, in host byte order.
fn replay<J: Js>(js: J, words: &J::Value, prefix: &J::Value) -> JsResult<J> {
    let prefix = effect_id(js, prefix)?;
    let bytes = js.copy_bytes(words)?;
    let (chunks, _) = bytes.as_chunks::<8>();
    let words: Vec<_> = chunks.iter().copied().map(f64::from_ne_bytes).collect();
    let positions =
        crate::history::replay::project_words(prefix, words).map_err(|e| js.error("TypeError", &e.to_string()))?;
    let mut reply = Vec::with_capacity(positions.len() * 4);
    for position in positions {
        reply.extend_from_slice(&position.to_ne_bytes());
    }
    js.own_bytes(reply)
}

fn create<J: Js>(js: J, api: J::Value, owner: J::Value, limits: J::Value) -> JsResult<J> {
    let state = js.record_static(&[
        ("owner", owner),
        ("log", js.array(&[])?),
        ("validation", super::history_validation::initial_state(js, &api)?),
        ("limits", limits),
    ])?;
    let history = History {
        js,
        state,
        api,
        journal: Rc::default(),
    };
    history.api("trackHistoryJournal", &[history.get("owner")?, history.get("log")?])?;
    history.facade()
}

impl<J: Js> History<J> {
    fn facade(&self) -> JsResult<J> {
        let js = self.js;
        let journal = Rc::clone(&self.journal);
        bind_methods(
            js,
            (&self.api, &self.state),
            &[
                "append",
                "appendBatch",
                "entries",
                "messages",
                "surface",
                "generation",
                "snapshot",
                "configureImageRetention",
                "imageRetentionPolicy",
                "imageRetentionSnapshot",
                "recordImageRetention",
                "hydrate",
            ],
            move |api, state, name, args| {
                History {
                    js,
                    state,
                    api,
                    journal: Rc::clone(&journal),
                }
                .method(name, args)
            },
        )
    }

    fn method(&self, name: &str, [first, second]: [J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        match name {
            "append" => {
                let row = js.record_static(&[("event", first), ("surfaceOp", second)])?;
                js.get_static(&self.append_batch(js.array(&[row])?)?, "0")
            }
            "appendBatch" => self.append_batch(first),
            "entries" => freeze(js, self.entries()?),
            "messages" | "surface" => self.project(name),
            "generation" => Ok(js.number(f64::from(self.journal.borrow().generation()))),
            "snapshot" => self.snapshot(),
            "imageRetentionPolicy" => self.get("retention"),
            "imageRetentionSnapshot" => self.image_snapshot(),
            "configureImageRetention" => {
                self.apply_images(self.api("resolveImageRetention", &[first])?, js.undefined())
            }
            "recordImageRetention" => self.record_images(&first),
            "hydrate" => self.hydrate(&first),
            _ => Err(js.error("TypeError", "Unknown history host operation")),
        }
    }

    fn entries(&self) -> JsResult<J> {
        let js = self.js;
        let log = self.get("log")?;
        let committed = js.number(f64::from(self.journal.borrow().len()));
        if number(js, &js.get_static(&log, "length")?) >= number(js, &committed) {
            return js.call_static(&log, "slice", &[js.number(0.0), committed]);
        }
        let data = log;
        let pick = super::callback::bind_callback(js, &data, move |[log, slot, _]| get_at(js, &log, slot))?;
        let slots = self
            .journal
            .borrow()
            .payload_slots()
            .iter()
            .map(|&slot| js.number(f64::from(slot)))
            .collect::<Vec<_>>();
        js.call_static(&js.global_value("Array")?, "from", &[js.array(&slots)?, pick])
    }

    fn project(&self, name: &str) -> JsResult<J> {
        let entries = self.entries()?;
        let changed = self.journal.borrow().generation() != 0;
        let hook = if name == "messages" {
            "projectStoredMessages"
        } else {
            "projectStoredHistory"
        };
        self.api(hook, &[entries, self.js.boolean(changed)])
    }

    fn snapshot(&self) -> JsResult<J> {
        let js = self.js;
        let snapshot = js.record_static(&[("version", js.number(1.0)), ("entries", self.entries()?)])?;
        self.api(
            "freezeDetachedHistory",
            &[js.global_call("structuredClone", &[snapshot])?],
        )
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, value)
    }

    fn api(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.api, name, args)
    }

    fn add_images(&self, first: &J::Value, counts: &J::Value, persist: bool) -> JsResult<J, ()> {
        let js = self.js;
        let first = effect_id(js, first)?;
        let counts = js
            .elements(counts)?
            .iter()
            .map(|value| effect_id(js, value))
            .collect::<JsResult<J, Vec<_>>>()?;
        self.journal.borrow_mut().add_images(first, &counts, persist);
        Ok(())
    }

    fn journals(&self) -> JsResult<J, Journals<J>> {
        Ok(Journals {
            js: self.js,
            hooks: self.js.get_static(&self.api, "historyJournalHooks")?,
        })
    }

    fn commit(&self, entries: J::Value, bytes: J::Value) -> JsResult<J> {
        let js = self.js;
        let log = self.get("log")?;
        let hooks = self.journals()?;
        if number(js, &js.get_static(&entries, "length")?) >= 512.0
            && hooks.raw_rows(&entries)?
            && let Some(push) = hooks.append_method(&log)?
            && js.truthy(&self.api(
                "onlyAppends",
                &[entries.clone(), js.get_static(&hooks.hooks, "hostClones")?],
            )?)
        {
            let count = effect_id(js, &js.get_static(&entries, "length")?)? as usize;
            self.journal.borrow_mut().commit(&vec![0; count], number(js, &bytes));
            return push_rows(js, &log, &entries, &push);
        }
        let rows = js.elements(&entries)?;
        let mut replacements = Vec::with_capacity(rows.len());
        for entry in &rows {
            let append = js.equal(&js.get_static(entry, "surfaceOp")?, &js.string("append"));
            replacements.push(u8::from(!append));
        }
        self.journal.borrow_mut().commit(&replacements, number(js, &bytes));
        let owner = self.get("owner")?;
        hooks.append_to_log(&owner, &log, rows)?;
        Ok(js.undefined())
    }

    fn replace_validation(&self, state: J::Value) -> JsResult<J> {
        let discarded = self.get("validation")?;
        self.set("validation", &state)?;
        free_index(self.js, &discarded)
    }

    fn hydrate(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.commit(js.get_static(input, "entries")?, js.get_static(input, "bytes")?)?;
        self.replace_validation(js.get_static(input, "validation")?)?;
        let pruned = js.get_static(input, "pruned")?;
        let metrics = js.opt_get_static(&pruned, "persistedMetrics")?;
        if !js.is_undefined(&metrics) {
            self.retain_metrics(true, &metrics)?;
        }
        let policy = js.get_static(input, "retention")?;
        if !js.is_undefined(&policy) {
            self.apply_images(policy, js.opt_get_static(&pruned, "imageCounts")?)?;
        }
        let owner = self.get("owner")?;
        self.api("excludeHostClone", &[owner.clone(), js.get_static(input, "clone")?])?;
        Ok(owner)
    }
}

fn get_at<J: Js>(js: J, target: &J::Value, index: J::Value) -> JsResult<J> {
    if let Some(index) = js.numeric(&index) {
        return js.get(target, &index.to_string());
    }
    js.call_static(&js.global_value("Reflect")?, "get", &[target.clone(), index])
}

fn number<J: Js>(js: J, value: &J::Value) -> f64 {
    js.numeric(value).unwrap_or(f64::NAN)
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Object")?, "freeze", &[value])
}

fn free_index<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    js.opt_call(&js.get_static(state, "index")?, "free", &[])
}

fn push_rows<J: Js>(js: J, log: &J::Value, rows: &J::Value, push: &J::Value) -> JsResult<J> {
    let mut start = 0.;
    while start < number(js, &js.get_static(rows, "length")?) {
        let reflect = js.get_static(&js.global()?, "Reflect")?;
        let apply = js.get_static(&reflect, "apply")?;
        let part = js.call_static(rows, "slice", &[js.number(start), js.number(start + 512.)])?;
        js.invoke(&apply, &reflect, &[push.clone(), log.clone(), part])?;
        start += 512.;
    }
    Ok(js.undefined())
}

/// Rebuild the admission index of rows this module already owns.
fn validate<J: Js>(js: J, api: &J::Value, rows: &J::Value) -> JsResult<J> {
    let native = js.truthy(&js.call_static(api, "usesNativeHistoryClone", &[])?);
    super::history_validation::entries(js, rows, (native, js.get_static(api, "historyTextReader")?))
}
