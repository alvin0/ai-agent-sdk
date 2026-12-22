use super::{Js, JsResult, team_support, team_wake_state};
use crate::{
    js_glue::{Type, callback::bind_callback},
    team::Roster,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) fn create<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let options = js.get_static(&args, "0")?;
    let id = js.get_static(&options, "id")?;
    let id = js
        .text(&id)
        .ok_or_else(|| js.error("TypeError", "Expected a team id"))?;
    let limit = js.get_static(&options, "maxMembers")?;
    let limit = js
        .numeric(&limit)
        .ok_or_else(|| js.error("TypeError", "Expected a team member limit"))?;
    let members = js.new_instance("Map", &[])?;
    let data = js.record_static(&[("options", options), ("members", members), ("hooks", hooks)])?;
    TeamRoster {
        js,
        data,
        state: Rc::new(State {
            roster: RefCell::new(Roster::new(id, limit)),
            next_slot: Cell::new(0),
        }),
    }
    .methods()
}

struct State {
    roster: RefCell<Roster>,
    next_slot: Cell<u32>,
}

struct TeamRoster<J: Js> {
    js: J,
    data: J::Value,
    state: Rc<State>,
}

impl<J: Js> TeamRoster<J> {
    fn methods(&self) -> JsResult<J> {
        let js = self.js;
        js.record_static(&[
            ("locals", self.view(true)?),
            ("remotes", self.view(false)?),
            ("attach", self.method(Self::attach)?),
            ("linkAgent", self.method(|roster, options, _| roster.link(options))?),
            ("detach", self.method(|roster, name, _| roster.detach(name))?),
            ("members", self.method(|roster, _, _| roster.members())?),
            (
                "requireLocalMember",
                self.method(|roster, name, _| roster.require(name, true))?,
            ),
            (
                "requireAddress",
                self.method(|roster, name, _| roster.require(name, false))?,
            ),
            (
                "releaseSlot",
                self.method(|roster, name, _| roster.reservation(name, true))?,
            ),
            (
                "reserveSlot",
                self.method(|roster, name, _| {
                    roster.reservation(name, false)?;
                    Ok(roster.js.undefined())
                })?,
            ),
            ("unlink", self.method(Self::unlink)?),
            ("clear", self.method(|roster, _, _| roster.clear())?),
        ])
    }

    fn method(&self, callback: impl Fn(&Self, J::Value, J::Value) -> JsResult<J> + 'static) -> JsResult<J> {
        let js = self.js;
        let state = Rc::clone(&self.state);
        bind_callback(js, &self.data, move |[data, first, second]| {
            callback(
                &Self {
                    js,
                    data,
                    state: Rc::clone(&state),
                },
                first,
                second,
            )
        })
    }

    fn option(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.js.get_static(&self.data, "options")?, key)
    }

    fn helper(&self, key: &'static str, values: &[J::Value]) -> JsResult<J> {
        self.js
            .call_static(&self.js.get_static(&self.data, "hooks")?, key, values)
    }

    fn slots(&self, method: &'static str, values: &[J::Value]) -> JsResult<J> {
        self.js
            .call_static(&self.js.get_static(&self.data, "members")?, method, values)
    }

    fn name(&self, name: J::Value) -> JsResult<J, String> {
        let js = self.js;
        let name = self.helper("memberName", &[name])?;
        if let Some(text) = js.text(&name)
            && !text.contains('\u{fffd}')
        {
            return Ok(text);
        }
        let encoded = js.stringify(name)?;
        serde_json::from_str(&js.text(&encoded).unwrap_or_default())
            .map_err(|error| js.error("Error", &error.to_string()))
    }

    fn view(&self, local: bool) -> JsResult<J> {
        self.js.record_static(&[
            ("get", self.method(move |roster, name, _| roster.lookup(&name, local))?),
            ("values", self.method(move |roster, _, _| roster.values(local))?),
        ])
    }

    fn lookup(&self, name: &J::Value, local: bool) -> JsResult<J> {
        let js = self.js;
        let Some(name) = js.text(name) else {
            return Ok(js.undefined());
        };
        self.lookup_name(&name, local)
    }

    fn lookup_name(&self, name: &str, local: bool) -> JsResult<J> {
        let js = self.js;
        let slot = self.state.roster.borrow().lookup(name, local);
        match slot {
            Some(slot) => self.slots("get", &[js.number(f64::from(slot))]),
            None => Ok(js.undefined()),
        }
    }

    fn values(&self, local: bool) -> JsResult<J> {
        let js = self.js;
        let slots = self.state.roster.borrow().slots(local).collect::<Vec<_>>();
        let values = slots
            .into_iter()
            .map(|slot| self.slots("get", &[js.number(f64::from(slot))]))
            .collect::<JsResult<J, Vec<_>>>()?;
        js.array(&values)
    }

    fn map_error<T>(&self, result: Result<T, String>) -> JsResult<J, T> {
        result.map_err(|message| self.js.error("Error", &message))
    }

    fn attach(&self, session: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = if js.is_undefined(&options) {
            js.object()?
        } else {
            options
        };
        let name = js.get(&options, "name")?;
        let id = if js.nullish(&name) {
            js.get(&js.get(&session, "definition")?, "id")?
        } else {
            name
        };
        let name = self.name(id)?;
        self.map_error(self.state.roster.borrow().admit(&name))?;
        let role = js.get(&options, "role")?;
        let role = if js.nullish(&role) {
            js.string(self.state.roster.borrow().default_role())
        } else {
            role
        };
        if js.equal(&role, &js.string("lead")) {
            self.map_error(self.state.roster.borrow().admit_lead())?;
        }
        let member = js.record(&[
            ("kind", js.string("local")),
            ("name", js.string(&name)),
            ("role", role),
            ("access", team_support::access(js, &options)?),
            ("session", session),
        ])?;
        team_wake_state::attach(js, &member)?;
        for field in [
            "wakeTask",
            "wakeController",
            "error",
            "outcome",
            "pendingStart",
            "steerController",
        ] {
            js.define(&member, field, &js.undefined())?;
        }
        self.metadata(&member, &options, ("description", "member description"))?;
        self.metadata(&member, &options, ("instructions", "member instructions"))?;
        self.insert(name, &member, true)?;
        self.emit(member, "member-attached")
    }

    fn link(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let name = self.name(js.get(&options, "name")?)?;
        self.map_error(self.state.roster.borrow().admit(&name))?;
        if js.type_of(&js.opt_get(&js.get(&options, "transport")?, "send")?) != Type::Function {
            return Err(js.error("TypeError", "linked agent transport must implement send()"));
        }
        let member = js.record(&[
            ("kind", js.string("remote")),
            ("name", js.string(&name)),
            ("role", js.string("peer")),
            ("transport", js.get(&options, "transport")?),
            ("tail", js.call(&js.global_value("Promise")?, "resolve", &[])?),
            ("pending", js.number(0.0)),
            ("controllers", js.new_instance("Set", &[])?),
            ("error", js.undefined()),
        ])?;
        self.metadata(&member, &options, ("description", "linked agent description"))?;
        let slot = self.insert(name.clone(), &member, false)?;
        self.emit(member, "member-linked")?;
        self.disposer(js.string(&name), slot)
    }

    fn emit(&self, member: J::Value, kind: &str) -> JsResult<J> {
        let js = self.js;
        let options = js.get_static(&self.data, "options")?;
        let emit = js.get(&options, "emit")?;
        let event = js.record(&[
            ("type", js.string(kind)),
            ("member", team_support::member_view(js, &member)?),
        ])?;
        js.invoke(&emit, &options, &[event])?;
        Ok(js.undefined())
    }

    fn metadata(&self, member: &J::Value, options: &J::Value, (key, label): (&str, &str)) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_undefined(&js.get(options, key)?) {
            let value = self.helper(
                "boundedString",
                &[
                    js.get(options, key)?,
                    js.string(label),
                    self.option("maxMetadataBytes")?,
                ],
            )?;
            js.set(member, key, &value)?;
        }
        Ok(())
    }

    fn insert(&self, name: String, member: &J::Value, local: bool) -> JsResult<J> {
        let js = self.js;
        let slot = self
            .state
            .next_slot
            .get()
            .checked_add(1)
            .ok_or_else(|| js.error("Error", "Invalid team roster slot"))?;
        self.state.next_slot.set(slot);
        let lead = js.equal(&js.get_static(member, "role")?, &js.string("lead"));
        let replaced = self.state.roster.borrow_mut().insert(name, (local, lead), slot);
        if let Some(previous) = replaced {
            self.slots("delete", &[js.number(f64::from(previous))])?;
        }
        let slot = js.number(f64::from(slot));
        self.slots("set", &[slot.clone(), member.clone()])?;
        Ok(slot)
    }

    fn detach(&self, name: J::Value) -> JsResult<J> {
        let js = self.js;
        let member = self.require(name, true)?;
        if js.truthy(&js.get(&js.get(&member, "session")?, "isRunning")?)
            || !js.is_undefined(&js.get(&member, "wakeTask")?)
        {
            return Err(self.member_error("cannot detach running A2A member '", js.get(&member, "name")?)?);
        }
        let name = js.text(&js.get_static(&member, "name")?).unwrap_or_default();
        let slot = self.state.roster.borrow_mut().remove(&name, true, None);
        if let Some(slot) = slot {
            self.slots("delete", &[js.number(f64::from(slot))])?;
        }
        Ok(js.undefined())
    }

    fn members(&self) -> JsResult<J> {
        let js = self.js;
        let mut rows = js.elements(&self.values(true)?)?;
        rows.extend(js.elements(&self.values(false)?)?);
        let rows = rows
            .into_iter()
            .map(|member| team_support::member_view(js, &member))
            .collect::<JsResult<J, Vec<_>>>()?;
        js.call(&js.global_value("Object")?, "freeze", &[js.array(&rows)?])
    }

    fn require(&self, name: J::Value, local: bool) -> JsResult<J> {
        let js = self.js;
        let name = self.name(name)?;
        let member = self.lookup_name(&name, true)?;
        let member = if !local && js.nullish(&member) {
            self.lookup_name(&name, false)?
        } else {
            member
        };
        if js.is_undefined(&member) {
            let prefix = if local {
                "unknown local A2A member '"
            } else {
                "unknown A2A member '"
            };
            return Err(self.member_error(prefix, js.string(&name))?);
        }
        Ok(member)
    }

    fn member_error(&self, prefix: &str, name: J::Value) -> JsResult<J, J::Error> {
        let js = self.js;
        let concat = js.get(&js.get(&js.global_value("String")?, "prototype")?, "concat")?;
        let message = js.invoke(&concat, &js.string(prefix), &[name, js.string("'")])?;
        Ok(js.throw(js.new_instance("Error", &[message])?))
    }

    fn reservation(&self, name: J::Value, released: bool) -> JsResult<J> {
        let name = self.name(name)?;
        let result = self.state.roster.borrow_mut().set_reservation(&name, released);
        Ok(self.js.boolean(self.map_error(result)?))
    }

    fn unlink(&self, name: J::Value, slot: J::Value) -> JsResult<J> {
        let js = self.js;
        let name = js.text(&name).unwrap_or_default();
        let current = self.state.roster.borrow().lookup(&name, false);
        if let Some(current) = current
            && js.equal(&js.number(f64::from(current)), &slot)
        {
            let member = self.slots("get", std::slice::from_ref(&slot))?;
            let pending = js.get(&member, "pending")?;
            if js.numeric(&pending).unwrap_or_default() > 0.0 {
                return Err(self.member_error("cannot unlink running A2A member '", js.string(&name))?);
            }
            self.state.roster.borrow_mut().remove(&name, false, Some(current));
            self.slots("delete", &[slot])?;
        }
        Ok(js.undefined())
    }

    fn disposer(&self, name: J::Value, slot: J::Value) -> JsResult<J> {
        let js = self.js;
        let unlink = self.method(Self::unlink)?;
        let ticket = js.record(&[("unlink", unlink), ("name", name), ("slot", slot)])?;
        bind_callback(js, &ticket, move |[ticket, _, _]| {
            let unlink = js.get_static(&ticket, "unlink")?;
            if !js.is_undefined(&unlink) {
                js.invoke(
                    &unlink,
                    &js.undefined(),
                    &[js.get_static(&ticket, "name")?, js.get_static(&ticket, "slot")?],
                )?;
                js.set_static(&ticket, "unlink", &js.undefined())?;
            }
            Ok(js.undefined())
        })
    }

    fn clear(&self) -> JsResult<J> {
        self.state.roster.borrow_mut().clear();
        self.slots("clear", &[])?;
        Ok(self.js.undefined())
    }
}
