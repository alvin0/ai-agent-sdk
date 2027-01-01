use super::{Executor, Js, JsResult, callback_with, from_ref, map_values, now, policy, text};
use crate::a2a::capacity::{ANONYMOUS, Capacity, SessionUse};
use crate::a2a::opening::Interest;
use crate::js_glue::promise::{Scope, promise};

impl<J: Js> Executor<J> {
    pub(super) async fn acquire(&self, scope: &Scope<J>, context: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let key = self.session_key(context, signal);
        let key = scope
            .wait_result(key.and_then(|key| self.abortable(key, signal)))
            .await?;
        let time = now(js)?;
        self.prune(&time)?;
        let slot = self.slot([context, signal], &key, &time)?;
        let active = js.get(&slot, "active")?;
        self.check_capacity(active.clone(), Capacity::Tasks)?;
        self.update_active(&slot, &active, SessionUse::Acquire)?;
        js.set(&slot, "lastAccess", &time)?;
        let pending = js.get(&slot, "pending")?;
        let result = scope.wait_result(self.abortable(pending, signal)).await;
        match result {
            Ok(session) => js.record(&[("key", key), ("slot", slot), ("state", session)]),
            Err(error) => {
                let last = self.update_active(&slot, &js.get(&slot, "active")?, SessionUse::Rejected)?;
                if Interest::Conversation.abandon(last) && js.truthy(&js.get(signal, "aborted")?) {
                    remove_slot(js, &self.sessions, &key, &slot)?;
                }
                Err(error)
            }
        }
    }

    fn prune(&self, time: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let ttl = self.limit("sessionTtlMs")?;
        for entry in map_values(js, &self.sessions, "entries")? {
            let slot = js.get(&entry, "1")?;
            if js.numeric(&js.get(&slot, "active")?) == Some(0.0)
                && js.truthy(&policy(
                    js,
                    "expired",
                    &[time.clone(), js.get(&slot, "lastAccess")?, ttl.clone()],
                )?)
            {
                js.call(&self.sessions, "delete", &[js.get(&entry, "0")?])?;
            }
        }
        Ok(())
    }

    fn slot(&self, [context, signal]: [&J::Value; 2], key: &J::Value, time: &J::Value) -> JsResult<J> {
        let js = self.js;
        let slot = js.call(&self.sessions, "get", from_ref(key))?;
        if !js.is_undefined(&slot) {
            return Ok(slot);
        }
        self.check_capacity(js.get(&self.sessions, "size")?, Capacity::Sessions)?;
        let pending = self.create_session(context.clone(), key.clone(), signal.clone())?;
        let slot = js.record(&[
            ("pending", pending.clone()),
            ("active", js.number(0.0)),
            ("lastAccess", time.clone()),
        ])?;
        js.call(&self.sessions, "set", &[key.clone(), slot.clone()])?;
        let watch = js.record(&[
            ("sessions", self.sessions.clone()),
            ("key", key.clone()),
            ("slot", slot.clone()),
        ])?;
        let rejected = callback_with(js, &watch, |js, data, _| {
            remove_slot(
                js,
                &js.get(&data, "sessions")?,
                &js.get(&data, "key")?,
                &js.get(&data, "slot")?,
            )?;
            Ok(js.undefined())
        })?;
        js.call(&pending, "catch", &[rejected])?;
        Ok(slot)
    }

    fn check_capacity(&self, count: J::Value, kind: Capacity) -> JsResult<J, ()> {
        let js = self.js;
        let limit = self.limit(kind.field())?;
        if js.truthy(&policy(js, "atCapacity", &[count, limit.clone()])?) {
            let display = text(js, &[limit])?;
            let message = kind.message(&js.text(&display).unwrap_or_default());
            return Err(js.throw(js.new_instance("Error", &[js.string(&message)])?));
        }
        Ok(())
    }
    fn update_active(&self, slot: &J::Value, active: &J::Value, change: SessionUse) -> JsResult<J, bool> {
        let js = self.js;
        let (next, remove) = change.change(js.numeric(active).unwrap_or_default());
        js.set(slot, "active", &js.number(next))?;
        Ok(remove)
    }

    pub(super) fn release(&self, acquired: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let slot = js.get(acquired, "slot")?;
        let underflow = self.update_active(&slot, &js.get(&slot, "active")?, SessionUse::Release)?;
        js.set(&slot, "lastAccess", &now(js)?)?;
        if underflow && remove_slot(js, &self.sessions, &js.get(acquired, "key")?, &slot)? {
            return Err(js.error("Error", "A2A session reference count underflow"));
        }
        Ok(())
    }

    pub(super) fn abortable(&self, pending: J::Value, signal: &J::Value) -> JsResult<J> {
        self.helper("abortable", &[pending, signal.clone()])
    }

    fn session_key(&self, context: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state.clone();
        let context = context.clone();
        let signal = signal.clone();
        promise(js, |scope| async move {
            let executor = Self::new(js, state)?;
            let owner = executor.session_owner(&scope, &context, &signal).await?;
            let id = executor.helper(
                "boundedKey",
                &[js.get(&context, "contextId")?, js.string("A2A context id")],
            )?;
            js.stringify(js.array(&[owner, id])?)
        })
    }

    async fn session_owner(&self, scope: &Scope<J>, context: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let custom = self.option("sessionOwner")?;
        let user = js.get(&js.get(context, "context")?, "user")?;
        if !js.is_undefined(&custom) {
            let pending = self.call_user(Interest::Task, custom, [context, signal]);
            let owner = scope.wait_result(pending).await?;
            return self.helper("boundedKey", &[owner, js.string("A2A session owner")]);
        }
        if !js.equal(&js.opt_get(&user, "isAuthenticated")?, &js.boolean(true)) {
            return Ok(js.string(ANONYMOUS));
        }
        self.helper("boundedKey", &[js.get(&user, "userName")?, js.string("A2A principal")])
    }

    fn create_session(&self, context: J::Value, key: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state.clone();
        promise(js, |scope| async move {
            let executor = Self::new(js, state)?;
            let custom = executor.option("createSession")?;
            let session = if js.is_undefined(&custom) {
                executor.default_session(&scope, key).await?
            } else {
                scope
                    .wait_result(executor.call_user(Interest::Conversation, custom, [&context, &signal]))
                    .await?
            };
            let tail = js.call(&js.global_value("Promise")?, "resolve", &[])?;
            js.record(&[("session", session), ("tail", tail)])
        })
    }

    async fn default_session(&self, scope: &Scope<J>, key: J::Value) -> JsResult<J> {
        let js = self.js;
        let agent = self.option("agent")?;
        let create = js.get(&agent, "createSession")?;
        let options = js.object()?;
        js.spread(&options, self.option("sessionOptions")?)?;
        js.set(
            &options,
            "registry",
            &self.helper("requiredRegistry", &[self.option("registry")?])?,
        )?;
        let id = scope.wait_result(self.helper("scopedConversationId", &[key])).await?;
        js.set(&options, "conversationId", &id)?;
        js.invoke(&create, &agent, &[options])
    }

    fn call_user(&self, interest: Interest, operation: J::Value, [context, signal]: [&J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        let data = js.record(&[
            ("operation", operation),
            ("context", context.clone()),
            ("signal", signal.clone()),
        ])?;
        let callback = callback_with(js, &data, |js, data, _| {
            let args = [js.get(&data, "context")?, js.get(&data, "signal")?];
            js.invoke(&js.get(&data, "operation")?, &js.undefined(), &args)
        })?;
        let cancellation = if interest.abandon(false) {
            signal.clone()
        } else {
            js.undefined()
        };
        self.helper(
            "runA2AEffect",
            &[js.string(interest.callback()), callback, cancellation],
        )
    }
}

fn remove_slot<J: Js>(js: J, sessions: &J::Value, key: &J::Value, slot: &J::Value) -> JsResult<J, bool> {
    let found = js.call(sessions, "get", from_ref(key))?;
    if !js.equal(&found, slot) {
        return Ok(false);
    }
    js.call(sessions, "delete", from_ref(key))?;
    Ok(true)
}
