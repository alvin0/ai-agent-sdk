use super::*;
use crate::interop::ManagedBatchState;

#[derive(Default)]
pub(super) struct Coverage {
    targets: Map<String, Value>,
    ids: Vec<Value>,
    state: ManagedBatchState,
}

impl Coverage {
    pub(super) fn call(&mut self, op: &str, input: &Value) -> Reply {
        match op {
            "coverage.assign" => {
                for (i, target) in array(field(input, "names")).iter().enumerate() {
                    let id = array(field(input, "ids"))
                        .get(i)
                        .filter(|id| !id.is_null())
                        .unwrap_or(target);
                    self.assign(target, id.clone())?;
                }
                Ok(NIL)
            }
            "coverage.update" => {
                let slot = self
                    .targets
                    .get(text(input, "target"))
                    .and_then(Value::as_u64)
                    .and_then(|slot| u32::try_from(slot).ok())
                    .ok_or_else(|| error("Invalid managed batch target"))?;
                let status = match text(input, "status") {
                    "assigned" => 0,
                    "queued" => 1,
                    "running" => 2,
                    "completed" => 3,
                    "failed" => 4,
                    "cancelled" => 5,
                    _ => return Err(error("Invalid managed batch status")),
                };
                self.state
                    .update(slot, status, yes(input, "usable"))
                    .map(|done| json!(done))
                    .map_err(|e| error(e.to_string()))
            }
            "coverage.view" => self.view(),
            _ => Err(error("Unknown managed batch coverage operation")),
        }
    }

    fn assign(&mut self, target: &Value, id: Value) -> Result<(), Fault> {
        let name = target.as_str().unwrap_or_default();
        let existing = self.targets.get(name).and_then(Value::as_u64);
        let slot = existing.unwrap_or(self.ids.len() as u64);
        let slot = u32::try_from(slot).map_err(|e| error(e.to_string()))?;
        self.targets.insert(name.into(), json!(slot));
        if let Some(old) = self.ids.get_mut(slot as usize) {
            *old = id;
        } else {
            self.ids.push(id);
        }
        self.state.assign(slot).map_err(|e| error(e.to_string()))
    }
    fn view(&self) -> Reply {
        let view = self.state.view().map_err(|e| error(e.to_string()))?;
        let [completed, failed, pending, slots @ ..] = view.as_slice() else {
            return Err(error("Invalid managed batch coverage"));
        };
        let failed = *failed as usize;
        let pending = *pending as usize;
        let names = |from: usize, count: usize| {
            slots
                .iter()
                .skip(from)
                .take(count)
                .filter_map(|slot| self.ids.get(*slot as usize))
                .collect::<Vec<_>>()
        };
        Ok(
            json!({"completed":completed,"failed":names(0,failed),"pending":names(failed,pending),
            "deficit":names(failed+pending,usize::MAX)}),
        )
    }
}
