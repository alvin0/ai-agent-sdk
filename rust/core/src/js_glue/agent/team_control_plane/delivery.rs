use super::super::team_wake_state::Wake;
use super::{Js, JsResult, Team, overlay};
use crate::team::{
    composed_runtime::Observation,
    coordination::{self, WaitOwner},
    member_support,
};

impl<J: Js> Team<J> {
    pub(super) fn send(&self, request: J::Value) -> JsResult<J> {
        let js = self.js;
        self.active()?;
        if Observation::wakes(js.text(&js.get(&request, "delivery")?).as_deref()) {
            self.for_set("wakeGuards", |guard| {
                js.invoke(&guard, &js.undefined(), &[js.get(&request, "target")?])?;
                Ok(())
            })?;
        }
        let host = self.delivery_host()?;
        self.helper("sendTeamMessage", &[request, host])
    }

    fn delivery_host(&self) -> JsResult<J> {
        let js = self.js;
        let previous = self.get("deliveryHost")?;
        if !js.is_undefined(&previous) {
            return Ok(previous);
        }
        let host = js.record(&[
            ("teamId", self.get("id")?),
            ("maxMessageBytes", self.get("maxMessageBytes")?),
            ("maxLinkedResultBytes", self.get("maxLinkedResultBytes")?),
            ("mailbox", self.get("mailbox")?),
            (
                "requireLocalMember",
                self.bound(|team, [name, _, _, _]| team.local(name))?,
            ),
            (
                "requireAddress",
                self.bound(|team, [name, _, _, _]| team.address(name))?,
            ),
            (
                "scheduleWake",
                self.bound(|team, [member, seq, _, _]| team.schedule_wake(member, seq))?,
            ),
            (
                "dispatchRemote",
                self.bound(|team, [member, input, _, _]| team.dispatch_remote(member, input))?,
            ),
            ("emit", self.emitter()?),
        ])?;
        self.set("deliveryHost", host.clone())?;
        Ok(host)
    }

    fn dispatch_remote(&self, member: J::Value, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let host = js.record(&[
            ("maxMessages", self.get("maxMessages")?),
            ("maxLinkedResultBytes", self.get("maxLinkedResultBytes")?),
            ("operationTimeoutMs", self.get("operationTimeoutMs")?),
            ("lifecycle", js.get(&self.get("work")?, "signal")?),
            ("ownRemoteTask", self.get("ownRemoteTask")?),
            ("emit", self.emitter()?),
        ])?;
        self.helper("dispatchRemote", &[member, input, host])
    }

    pub(super) fn followup(&self, args: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        let [from, target, message, signal] = args;
        let request = js.record(&[
            ("from", from),
            ("target", target),
            ("message", message),
            ("delivery", js.string(coordination::FOLLOW_UP)),
        ])?;
        if !js.is_undefined(&signal) {
            js.define(&request, "signal", &signal)?;
        }
        self.public("sendMessage", &[request])
    }

    pub(super) fn wake(&self, name: J::Value, reason: J::Value) -> JsResult<J> {
        let js = self.js;
        self.for_set("wakeGuards", |guard| {
            js.invoke(&guard, &js.undefined(), std::slice::from_ref(&name))?;
            Ok(())
        })?;
        let member = self.local(name.clone())?;
        let reason = if js.is_undefined(&reason) {
            js.string(coordination::HOST_WAKE)
        } else {
            reason
        };
        self.part("observation", "wake", &[name, reason])?;
        let requested = Wake::get(js, &member)?.requested()?;
        let seq = js.number(coordination::next_wake(js.numeric(&requested)));
        self.schedule_wake(member, seq)
    }

    fn schedule_wake(&self, member: J::Value, sequence: J::Value) -> JsResult<J> {
        self.part("roster", "reserveSlot", &[self.js.get(&member, "name")?])?;
        self.part("work", "scheduleWake", &[member, sequence])
    }

    pub(super) fn notify_steer(&self, name: J::Value) -> JsResult<J> {
        let js = self.js;
        let member = self.local(name.clone())?;
        self.part("observation", "input", &[name])?;
        let controller = js.get(&member, "steerController")?;
        js.set(&member, "steerController", &js.undefined())?;
        if !js.nullish(&controller) {
            let reason = js.new_instance("Error", &[js.string(coordination::STEERED)])?;
            js.call(&controller, "abort", &[reason])?;
        }
        Ok(js.undefined())
    }

    pub(super) fn take_results(self, args: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        let [sender, targets, max, settled] = args;
        let mut members = Vec::new();
        let selected = self.part("results", "select", &[self.member_list()?, targets])?;
        for member in js.elements(&selected)? {
            let outcome = if js.nullish(&settled) {
                js.undefined()
            } else {
                js.call(&settled, "get", &[js.get(&member, "name")?])?
            };
            let member = if js.is_undefined(&outcome) {
                member
            } else {
                overlay(
                    js,
                    member,
                    &[
                        ("status", js.string(member_support::member_status(false, false, false))),
                        ("outcome", outcome),
                    ],
                )?
            };
            members.push(member);
        }
        self.part("results", "take", &[sender, js.array(&members)?, max])
    }

    pub(super) fn capture_results(self, [sender, targets, retained, _]: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        let retained = if js.is_undefined(&retained) {
            js.boolean(WaitOwner::Team.retain())
        } else {
            retained
        };
        self.part("results", "capture", &[sender, self.member_list()?, targets, retained])
    }

    pub(super) fn release_slot(&self, name: J::Value) -> JsResult<J> {
        let js = self.js;
        let changed = js.truthy(&self.part("roster", "releaseSlot", std::slice::from_ref(&name))?);
        if let Some(kind) = coordination::slot_event(changed) {
            self.part(
                "observation",
                "record",
                &[js.record(&[("kind", js.string(kind)), ("member", name)])?],
            )?;
        }
        Ok(js.undefined())
    }

    pub(super) fn begin_wait(&self, sender: J::Value, targets: J::Value) -> JsResult<J> {
        let js = self.js;
        self.for_set("waitGuards", |guard| {
            js.invoke(&guard, &js.undefined(), &[sender.clone(), targets.clone()])?;
            Ok(())
        })?;
        let resolve = self.bound(|team, [name, _, _, _]| team.address(name))?;
        self.part("coordination", "beginWait", &[resolve, sender, targets])
    }

    pub(super) fn wait_for_batch(self, [sender, targets, idle, context]: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        let host = self.tools_host(idle, true)?;
        let caller = js.record(&[("name", sender.clone()), ("sender", sender)])?;
        let args = js.record(&[("targets", targets)])?;
        self.helper("executeTeamWait", &[host, caller, args, context])
    }

    fn capture_for(owner: WaitOwner) -> super::Callback<J> {
        if matches!(owner, WaitOwner::Batch) {
            |team, [sender, _, _, _]| {
                let js = team.js;
                team.capture_results([
                    sender,
                    js.array(&[])?,
                    js.boolean(WaitOwner::Batch.retain()),
                    js.undefined(),
                ])
            }
        } else {
            Self::capture_results
        }
    }

    pub(super) fn tools_host(&self, idle: J::Value, batch: bool) -> JsResult<J> {
        let js = self.js;
        let owner = WaitOwner::new(batch);
        let capture = Self::capture_for(owner);
        let mut bindings: Vec<(&str, super::Callback<J>)> = vec![
            ("assertActive", |team, _| team.active()),
            ("members", |team, _| team.member_list()),
            ("retainedResult", |team, [target, _, _, _]| {
                team.part("results", "retained", &[target])
            }),
            ("takeResults", Self::take_results),
            ("captureResults", capture),
            ("sendMessage", |team, [request, _, _, _]| {
                team.public("sendMessage", &[request])
            }),
            ("followup", |team, args| team.public("followup", &args)),
            ("member", |team, [name, _, _, _]| {
                team.js
                    .call(&team.js.get(&team.get("roster")?, "locals")?, "get", &[name])
            }),
        ];
        if matches!(owner, WaitOwner::Team) {
            bindings.extend([
                (
                    "beginWait",
                    (|team: Self, [from, targets, _, _]| team.public("beginWait", &[from, targets]))
                        as super::Callback<J>,
                ),
                (
                    "whenIdle",
                    (|team: Self, [name, signal, _, _]| team.public("whenIdle", &[name, signal])) as super::Callback<J>,
                ),
            ]);
        }
        let host = self.callbacks(
            if matches!(owner, WaitOwner::Batch) {
                "batchTools"
            } else {
                "tools"
            },
            &bindings,
        )?;
        for key in ["waitTimeoutMs", "minWaitTimeoutMs"] {
            js.set(&host, key, &self.get(key)?)?;
        }
        if matches!(owner, WaitOwner::Batch) {
            js.set(&host, "whenIdle", &idle)?;
            js.set(
                &host,
                "beginWait",
                &js.function(move |_| js.function(move |_| Ok(js.undefined())))?,
            )?;
        }
        Ok(host)
    }
}
