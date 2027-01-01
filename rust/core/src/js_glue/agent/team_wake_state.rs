use super::{Js, JsResult};
use crate::interop::TeamWakeState;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

thread_local! {
    static NEXT_MEMBER: Cell<u32> = const { Cell::new(0) };
    static MEMBERS: RefCell<HashMap<MemberKey, Weak<State>>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct MemberKey(u32);

struct State {
    key: MemberKey,
    wake: RefCell<TeamWakeState>,
}

impl Drop for State {
    fn drop(&mut self) {
        let _ = MEMBERS.try_with(|members| members.borrow_mut().remove(&self.key));
    }
}

pub(super) fn attach<J: Js>(js: J, member: &J::Value) -> JsResult<J, ()> {
    let key = NEXT_MEMBER
        .with(|next| {
            let key = next.get().checked_add(1)?;
            next.set(key);
            Some(MemberKey(key))
        })
        .ok_or_else(|| js.error("Error", "Team wake handles exhausted"))?;
    let state = Rc::new(State {
        key,
        wake: RefCell::default(),
    });
    MEMBERS.with(|members| {
        members.borrow_mut().insert(key, Rc::downgrade(&state));
    });
    // The anchor owns only Rust data. Member and session references remain
    // visible to the JavaScript collector.
    let anchor = js.function(move |_| Ok(js.number(f64::from(state.key.0))))?;
    js.set_static(member, "wakeKey", &js.number(f64::from(key.0)))?;
    js.set_static(member, "wakeOwner", &anchor)
}

pub(super) struct Wake<J: Js> {
    js: J,
    source: Source<J::Value>,
}

enum Source<V> {
    Owned(Rc<State>),
    Compatibility(V),
}

impl<J: Js> Wake<J> {
    pub(super) fn get(js: J, member: &J::Value) -> JsResult<J, Self> {
        let key = js.get_static(member, "wakeKey")?;
        let source = if js.is_undefined(&key) {
            // A host-supplied member fixture can provide the original carrier.
            Source::Compatibility(js.get_static(member, "wakeState")?)
        } else {
            let key = js
                .numeric(&key)
                .filter(|id| *id >= 1.0 && *id <= f64::from(u32::MAX) && id.fract() == 0.0)
                .ok_or_else(|| js.error("TypeError", "Invalid team wake handle"))?;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "Validated integral u32 range"
            )]
            let key = MemberKey(key as u32);
            let state = MEMBERS
                .with(|members| members.borrow().get(&key).and_then(Weak::upgrade))
                .ok_or_else(|| js.error("Error", "Team wake handle has expired"))?;
            Source::Owned(state)
        };
        Ok(Self { js, source })
    }

    pub(super) fn pending(&self) -> JsResult<J, bool> {
        self.read("pending", &[], TeamWakeState::pending)
    }

    pub(super) fn after_delivery(&self) -> JsResult<J, Option<J::Value>> {
        match &self.source {
            Source::Owned(state) => Ok(state.wake.borrow().after_delivery().map(|n| self.js.number(n))),
            Source::Compatibility(_) => self.pending()?.then(|| self.requested()).transpose(),
        }
    }

    pub(super) fn requested(&self) -> JsResult<J> {
        match &self.source {
            Source::Owned(state) => Ok(self.js.number(state.wake.borrow().requested())),
            Source::Compatibility(wake) => self.js.call_static(wake, "requested", &[]),
        }
    }

    pub(super) fn confirm_idle(&self, requested: J::Value) -> JsResult<J, bool> {
        self.read("confirmIdle", std::slice::from_ref(&requested), |wake| {
            wake.confirm_idle(self.js.numeric(&requested).unwrap_or(f64::NAN))
        })
    }

    fn read(
        &self,
        compatibility: &'static str,
        values: &[J::Value],
        read: impl FnOnce(&TeamWakeState) -> bool,
    ) -> JsResult<J, bool> {
        match &self.source {
            Source::Owned(state) => Ok(read(&state.wake.borrow())),
            Source::Compatibility(wake) => Ok(self.js.truthy(&self.js.call_static(wake, compatibility, values)?)),
        }
    }

    pub(super) fn request(&self, sequence: J::Value, has_task: bool) -> JsResult<J, bool> {
        match &self.source {
            Source::Owned(state) => {
                let sequence = self.js.numeric(&sequence).unwrap_or(f64::NAN);
                Ok(state.wake.borrow_mut().request(sequence, has_task))
            }
            Source::Compatibility(wake) => Ok(self.js.truthy(&self.js.call_static(
                wake,
                "request",
                &[sequence, self.js.boolean(has_task)],
            )?)),
        }
    }

    pub(super) fn consume(&self, sequence: J::Value) -> JsResult<J, ()> {
        match &self.source {
            Source::Owned(state) => state
                .wake
                .borrow_mut()
                .consume(self.js.numeric(&sequence).unwrap_or(f64::NAN)),
            Source::Compatibility(wake) => {
                self.js.call_static(wake, "consume", &[sequence])?;
            }
        }
        Ok(())
    }

    pub(super) fn cancel_remaining(&self, already_reported: bool) -> JsResult<J, bool> {
        match &self.source {
            Source::Owned(state) => Ok(state.wake.borrow_mut().cancel_remaining(already_reported)),
            Source::Compatibility(wake) => Ok(self.js.truthy(&self.js.call_static(
                wake,
                "cancelRemaining",
                &[self.js.boolean(already_reported)],
            )?)),
        }
    }
}
