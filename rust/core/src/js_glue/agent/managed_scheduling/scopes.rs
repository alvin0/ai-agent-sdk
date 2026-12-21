use super::{Js, JsResult, Scheduling, array_from, decode, encode, is, status};
use crate::interop::managed_worker_state;
use serde_json::{Value, json};

struct Candidate<V> {
    kind: &'static str,
    request: V,
    worker: Option<V>,
}

struct ScopeRead<V> {
    request: V,
    dependencies: V,
    roster: V,
    slots: Vec<V>,
    candidates: Vec<Candidate<V>>,
    conflicts: Option<V>,
}

impl<V: Clone> ScopeRead<V> {
    fn identify<J: Js<Value = V>>(&mut self, js: J, worker: V) -> usize {
        if let Some(index) = self.slots.iter().position(|known| js.equal(known, &worker)) {
            return index;
        }
        let index = self.slots.len();
        self.slots.push(worker);
        index
    }
}

impl<J: Js> Scheduling<J> {
    pub(super) fn scopes(&self, request: &J::Value, dependencies: &J::Value) -> JsResult<J> {
        let js = self.js;
        let policy = self.policy()?;
        let name = js.get(request, "name")?;
        let writes = js.get(request, "writes")?;
        let empty = js.equal(&js.get(&writes, "length")?, &js.number(0.0));
        let input = json!({"policy": encode(js, policy)?, "name": encode(js, name)?, "empty": empty});
        let roster = js.new_instance("Set", &[])?;
        let mut state = ScopeRead {
            request: request.clone(),
            dependencies: dependencies.clone(),
            roster,
            slots: Vec::new(),
            candidates: Vec::new(),
            conflicts: None,
        };
        let result = self.effect_policy("teamManagedScopes", &input, |effect, index| {
            self.read_scope(&mut state, effect, index)
        })?;
        decode(js, &result)
    }

    fn read_scope(&self, state: &mut ScopeRead<J::Value>, effect: &str, index: Value) -> JsResult<J, Value> {
        let js = self.js;
        let index = index.as_u64().and_then(|index| usize::try_from(index).ok());
        if effect == "roots" || effect == "edges" {
            let dependencies = if effect == "roots" {
                state.dependencies.clone()
            } else {
                let worker = index
                    .and_then(|index| state.slots.get(index))
                    .ok_or_else(|| js.error("Error", "Missing worker dependency"))?;
                js.get(worker, "dependencies")?
            };
            let ids = js
                .elements(&dependencies)?
                .into_iter()
                .map(|worker| state.identify(js, worker))
                .collect::<Vec<_>>();
            return Ok(json!(ids));
        }
        if effect == "workers" {
            state.candidates = self.candidates(&state.roster)?;
            return Ok(json!(state.candidates.len()));
        }
        let candidate = index
            .and_then(|index| state.candidates.get(index))
            .ok_or_else(|| js.error("Error", "Missing write scope candidate"))?;
        match effect {
            "candidate" => {
                let kind = candidate.kind;
                let name = encode(js, js.get(&candidate.request, "name")?)?;
                let Some(worker) = candidate.worker.clone() else {
                    return Ok(json!({"kind": kind, "name": name}));
                };
                let id = state.identify(js, worker.clone());
                let active = managed_worker_state(status(js, &worker)?) & 1 != 0;
                Ok(json!({"kind": kind, "name": name, "id": id, "active": active}))
            }
            "working" => {
                let worker = candidate
                    .worker
                    .as_ref()
                    .ok_or_else(|| js.error("Error", "Missing write scope worker"))?;
                Ok(Value::Bool(self.working(worker, &state.roster)?))
            }
            _ => {
                let check = conflicts(&mut state.conflicts, || {
                    prepare(js, &self.hooks, js.get(&state.request, "writes")?)
                })?;
                encode(js, js.call(check, "all", &[js.get(&candidate.request, "writes")?])?)
            }
        }
    }

    fn candidates(&self, roster: &J::Value) -> JsResult<J, Vec<Candidate<J::Value>>> {
        let js = self.js;
        for member in js.elements(&self.members()?)? {
            if is(js, &js.get(&member, "status")?, "running") {
                js.call(roster, "add", &[js.get(&member, "conversationId")?])?;
            }
        }
        let mut candidates = Vec::new();
        for kind in ["worker", "draining", "preparing"] {
            let items = match kind {
                "worker" => js.call(&self.workers()?, "values", &[])?,
                "draining" => self.map("keys", &[])?,
                _ => js.call(&self.host()?, "preparing", &[])?,
            };
            for item in js.elements(&array_from(js, items)?)? {
                candidates.push(Candidate {
                    kind,
                    request: js.get(&item, "request")?,
                    worker: (kind == "worker").then_some(item),
                });
            }
        }
        Ok(candidates)
    }
}

pub(super) fn prepare<J: Js>(js: J, hooks: &J::Value, writes: J::Value) -> JsResult<J> {
    js.call(hooks, "prepareScopeConflicts", &[writes])
}

pub(super) fn conflicts<V, E>(current: &mut Option<V>, prepare: impl FnOnce() -> Result<V, E>) -> Result<&V, E> {
    if let Some(value) = current {
        return Ok(value);
    }
    Ok(current.insert(prepare()?))
}
