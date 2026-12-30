use super::generation::default;
use crate::js_glue::{Js, JsResult, callback::callback_with, promise::promise};
use crate::provider_codex::{UNAVAILABLE, login::Grant};
use std::slice::from_ref;

pub(super) fn refresh<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let captured = js.call(&hooks, "captureCodexStore", &[js.get(&args, "0")?])?;
        let options = js.get(&args, "1")?;
        let operation = js.get(&args, "2")?;
        let initial = js.get(&args, "3")?;
        let snapshot = if js.nullish(&initial) {
            scope
                .wait_result(js.call(&hooks, "readStore", &[captured.clone(), operation.clone()]))
                .await?
        } else {
            initial
        };
        let file = js.get(&snapshot, "file")?;
        let current = js.opt_get(&file, "tokens")?;
        let token = default(js, js.opt_get(&current, "refresh_token")?, || Ok(js.null()))?;
        let label = js.get(&captured, "label")?;
        policy((js, &hooks), "refreshCurrent", js.array(&[token, label])?, None)?;
        let login = scope
            .wait_result(js.call(
                &hooks,
                "credentialLoginId",
                &[js.opt_get(&file, "loginId")?, js.get(&current, "refresh_token")?],
            ))
            .await?;
        let key = js.call(&js.string("codex:"), "concat", from_ref(&login))?;
        let signal = js.get(&operation, "signal")?;
        let frame = js.record(&[
            ("captured", captured),
            ("options", options),
            ("operation", operation),
            ("hooks", hooks.clone()),
            ("snapshot", snapshot),
            ("current", current),
            ("loginId", login),
        ])?;
        let work = callback_with(js, &frame, |js, frame, _| rotate(js, frame))?;
        js.call(&hooks, "withCredentialRefresh", &[key, signal, work])
    })
}

fn rotate<J: Js>(js: J, frame: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let hooks = js.get(&frame, "hooks")?;
        let snapshot = js.get(&frame, "snapshot")?;
        let current = js.get(&frame, "current")?;
        let input = js.record(&[
            ("revision", js.get(&snapshot, "revision")?),
            ("refreshToken", js.get(&current, "refresh_token")?),
        ])?;
        let callbacks = js.new_instance("Map", &[])?;
        for name in ["latest", "winner", "request", "commit"] {
            let effect = callback_with(js, &frame, move |js, frame, _| effect(js, frame, name))?;
            js.call(&callbacks, "set", &[js.string(name), effect])?;
        }
        let signal = js.get(&js.get(&frame, "operation")?, "signal")?;
        let host = js.record(&[("callbacks", callbacks)])?;
        scope
            .wait_result(js.call(&hooks, "task", &[js.string("codexRotate"), input, host, signal]))
            .await?;
        js.get(&frame, "result")
    })
}

fn effect<J: Js>(js: J, frame: J::Value, name: &str) -> JsResult<J> {
    let name = name.to_owned();
    promise(js, |scope| async move {
        let refresh = Refresh {
            js,
            frame: &frame,
            scope: &scope,
            hooks: js.get(&frame, "hooks")?,
        };
        match name.as_str() {
            "latest" => refresh.latest().await,
            "winner" => refresh.winner(),
            "request" => refresh.request().await,
            _ => refresh.commit().await,
        }
    })
}

struct Refresh<'a, J: Js> {
    js: J,
    frame: &'a J::Value,
    scope: &'a crate::js_glue::promise::Scope<J>,
    hooks: J::Value,
}

impl<J: Js> Refresh<'_, J> {
    async fn latest(&self) -> JsResult<J> {
        let js = self.js;
        let latest = self
            .scope
            .wait_result(js.call(
                &self.hooks,
                "readStore",
                &[js.get(self.frame, "captured")?, js.get(self.frame, "operation")?],
            ))
            .await?;
        js.set(self.frame, "latest", &latest)?;
        let tokens = js.opt_get(&js.get(&latest, "file")?, "tokens")?;
        js.record(&[
            ("revision", js.get(&latest, "revision")?),
            (
                "refreshToken",
                default(js, js.opt_get(&tokens, "refresh_token")?, || Ok(js.null()))?,
            ),
        ])
    }

    fn winner(&self) -> JsResult<J> {
        let js = self.js;
        let file = js.get(&js.get(self.frame, "latest")?, "file")?;
        let facts = js.array(&[js.opt_get(&file, "loginId")?, js.get(self.frame, "loginId")?])?;
        let tokens = callback_with(js, &file, |js, file, _| {
            Ok(js.boolean(js.truthy(&js.opt_get(&file, "tokens")?)))
        })?;
        let stale = callback_with(js, &js.array(&[self.hooks.clone(), file.clone()])?, |js, args, _| {
            js.call(&js.get(&args, "0")?, "shouldRefresh", &[js.get(&args, "1")?])
        })?;
        let effects = js.record(&[("tokens", tokens), ("stale", stale)])?;
        policy((js, &self.hooks), "refreshWinner", facts, Some(effects))?;
        let label = js.get(&js.get(self.frame, "captured")?, "label")?;
        let result = js.call(&self.hooks, "requireRefreshTokens", &[js.get(&file, "tokens")?, label])?;
        js.set(self.frame, "result", &result)?;
        Ok(js.null())
    }

    async fn request(&self) -> JsResult<J> {
        let js = self.js;
        let options = js.get(self.frame, "options")?;
        let refresh_token = js.get(&js.get(self.frame, "current")?, "refresh_token")?;
        let issuer = js.call(&self.hooks, "issuerOf", from_ref(&options))?;
        let request = (|| {
            let url = js.call(&issuer, "concat", &[js.string(Grant::Refresh.path())])?;
            let client = js.call(&self.hooks, "clientIdOf", from_ref(&options))?;
            let body = policy(
                (js, &self.hooks),
                "refreshBody",
                js.array(&[client, refresh_token])?,
                None,
            )?;
            let init = js.record(&[
                ("method", js.string(Grant::Refresh.method())),
                ("body", body),
                (
                    "headers",
                    js.record(&[("content-type", js.string(Grant::Refresh.content_type()))])?,
                ),
            ])?;
            js.call(&self.hooks, "oauthFetch", &[options.clone(), url, init])
        })();
        let response = match self.scope.wait_result(request).await {
            Ok(response) => response,
            Err(error) => {
                js.caught(error)?;
                let fault = js.construct(
                    &js.get(&self.hooks, "CodexRefreshError")?,
                    &[js.string(UNAVAILABLE), js.string("transient")],
                )?;
                return Err(js.throw(fault));
            }
        };
        js.set(self.frame, "response", &response)?;
        if !js.truthy(&js.get(&response, "ok")?) {
            let status = js.get(&response, "status")?;
            let body = self
                .scope
                .wait_result(js.call(&self.hooks, "readResponseText", &[response, options]))
                .await?;
            policy((js, &self.hooks), "refreshFailure", js.array(&[status, body])?, None)?;
        }
        Ok(js.null())
    }

    async fn commit(&self) -> JsResult<J> {
        let js = self.js;
        let response = js.get(self.frame, "response")?;
        let options = js.get(self.frame, "options")?;
        let parsed = self
            .scope
            .wait_result(js.call(
                &self.hooks,
                "readJson",
                &[response, js.string("the token endpoint"), options],
            ))
            .await?;
        let current = callback_with(js, &js.get(self.frame, "current")?, |js, current, args| {
            let field = args.first().cloned().unwrap_or_else(|| js.undefined());
            js.call(&js.global_value("Reflect")?, "get", &[current, field])
        })?;
        let account = callback_with(js, self.frame, |js, frame, _| {
            js.call(
                &js.get(&frame, "hooks")?,
                "resolveAccountId",
                &[js.get(&frame, "current")?],
            )
        })?;
        let effects = js.record(&[("current", current), ("account", account)])?;
        let updated = policy((js, &self.hooks), "refreshTokens", parsed, Some(effects))?;
        let snapshot = js.get(self.frame, "snapshot")?;
        let old = js.get(&snapshot, "file")?;
        let file = js.object()?;
        js.spread(&file, old.clone())?;
        js.set(&file, "loginId", &js.get(self.frame, "loginId")?)?;
        let mode = default(js, js.opt_get(&old, "auth_mode")?, || {
            Ok(js.string(crate::provider_codex::login::MODE))
        })?;
        js.set(&file, "auth_mode", &mode)?;
        js.set(&file, "tokens", &updated)?;
        let date = js.call(&js.new_instance("Date", &[])?, "toISOString", &[])?;
        js.set(&file, "last_refresh", &date)?;
        self.scope
            .wait_result(js.call(
                &self.hooks,
                "commitStore",
                &[
                    js.get(self.frame, "captured")?,
                    file,
                    js.get(&snapshot, "revision")?,
                    js.get(self.frame, "operation")?,
                ],
            ))
            .await?;
        js.set(self.frame, "result", &updated)?;
        Ok(js.null())
    }
}

pub(super) fn policy<J: Js>(
    (js, hooks): (J, &J::Value),
    operation: &str,
    facts: J::Value,
    effects: Option<J::Value>,
) -> JsResult<J> {
    js.call(
        hooks,
        "policy",
        &[js.string(operation), facts, effects.unwrap_or_else(|| js.undefined())],
    )
}
