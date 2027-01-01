use super::{generation::default, values::freeze};
use crate::composition::login::enrollment::{Enrollment, enroll};
use crate::js_glue::{
    Js, JsResult,
    callback::callback_with,
    promise::{Scope, promise},
};
use crate::provider_copilot::device;
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(
    js: J,
    action: &str,
    [first, second, third]: [J::Value; 3],
    hooks: J::Value,
) -> JsResult<J> {
    match action {
        "copilotDeviceCode" => promise(js, |scope| async move { device_code(js, &scope, &hooks, first).await }),
        _ => promise(js, |scope| async move {
            login(js, &scope, &hooks, [first, second, third]).await
        }),
    }
}

async fn device_code<J: Js>(js: J, scope: &Scope<J>, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let pinned = js.call(
        hooks,
        "issuerOf",
        &[
            js.string("oauthIssuer"),
            js.get(&options, "oauthIssuer")?,
            js.get(hooks, "issuer")?,
            options.clone(),
        ],
    )?;
    let url = js.call(hooks, "copilotUrl", &[pinned.clone(), js.get(hooks, "path")?])?;
    let headers = js.record(&[
        ("accept", js.string(device::MEDIA)),
        ("content-type", js.string(device::MEDIA)),
    ])?;
    let init = js.record(&[("method", js.string(device::METHOD)), ("headers", headers)])?;
    let request = js.record(&[
        ("pinned", pinned),
        ("url", url),
        ("operation", js.string("device code")),
        ("init", init),
    ])?;
    let fields = js.record(&[
        ("device", js.string("code")),
        ("clientId", client_id(js, hooks, &options)?),
        (
            "scope",
            default(js, js.get(&options, "scope")?, || js.get(hooks, "scope"))?,
        ),
    ])?;
    let state = js.array(&[hooks.clone(), options.clone()])?;
    let validate = callback_with(js, &state, |js, state, args| {
        let raw = args.first().cloned().unwrap_or_else(|| js.undefined());
        js.call(&js.get(&state, "0")?, "verificationUrlOf", &[raw, js.get(&state, "1")?])
    })?;
    let callbacks = js.new_instance(
        "Map",
        &[js.array(&[js.array(&[js.string("verificationUrl"), validate])?])?],
    )?;
    let result = scope
        .wait_result(js.call(hooks, "copilotHttpTask", &[request, options, fields, callbacks]))
        .await?;
    freeze(js, result)
}

async fn login<J: Js>(
    js: J,
    scope: &Scope<J>,
    hooks: &J::Value,
    [store, options, progress]: [J::Value; 3],
) -> JsResult<J> {
    let captured = js.call(hooks, "captureCopilotStore", &[store])?;
    let never_aborted = js.get(hooks, "neverAborted")?;
    let signal = default(js, js.get(&options, "signal")?, || Ok(never_aborted.clone()))?;
    let operation = js.record(&[("signal", signal), ("logger", js.get(hooks, "logger")?)])?;
    let effects = SignIn {
        js,
        scope,
        hooks,
        captured,
        operation,
        options,
        progress,
        never_aborted,
    };
    enroll(effects, None).await
}

struct SignIn<'a, J: Js> {
    js: J,
    scope: &'a Scope<J>,
    hooks: &'a J::Value,
    captured: J::Value,
    operation: J::Value,
    options: J::Value,
    progress: J::Value,
    never_aborted: J::Value,
}

impl<J: Js> Enrollment for SignIn<'_, J> {
    type Error = J::Error;
    type Revision = J::Value;
    type Prompt = J::Value;
    type Grant = J::Value;
    type Credential = (J::Value, J::Value);
    type Output = J::Value;

    async fn revision(&mut self) -> JsResult<J> {
        let Self {
            js,
            scope,
            hooks,
            ref operation,
            ref captured,
            ref never_aborted,
            ..
        } = *self;
        let read = callback_with(
            js,
            &js.array(&[hooks.clone(), captured.clone(), operation.clone()])?,
            |js, data, _| {
                js.call(
                    &js.get(&data, "0")?,
                    "readStore",
                    &[js.get(&data, "1")?, js.get(&data, "2")?],
                )
            },
        )?;
        scope
            .wait_result(js.call(hooks, "copilotEffect", &[read, never_aborted.clone()]))
            .await
    }

    async fn request(&mut self) -> JsResult<J> {
        self.scope
            .wait_result(
                self.js
                    .call(self.hooks, "requestCopilotDeviceCode", from_ref(&self.options)),
            )
            .await
    }

    async fn present(&mut self, code: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let prompt = callback_with(js, &js.array(&[self.progress.clone(), code.clone()])?, |js, data, _| {
            if let Err(error) = js.opt_call(&js.get(&data, "0")?, "onPrompt", &[js.get(&data, "1")?]) {
                js.caught(error)?;
            }
            Ok(js.undefined())
        })?;
        self.scope
            .wait_result(js.call(self.hooks, "copilotEffect", &[prompt]))
            .await?;
        Ok(())
    }

    async fn poll(&mut self, code: J::Value) -> JsResult<J> {
        let args = [code, self.options.clone(), self.progress.clone()];
        self.scope
            .wait_result(self.js.call(self.hooks, "pollForCopilotToken", &args))
            .await
    }

    async fn issue(&mut self, token: J::Value) -> JsResult<J, Self::Credential> {
        let file = credential(self.js, self.hooks, &self.options, &token)?;
        Ok((file, token))
    }

    async fn commit(self, (file, token): Self::Credential, initial: J::Value) -> JsResult<J> {
        let Self {
            js,
            hooks,
            scope,
            captured,
            operation,
            never_aborted,
            ..
        } = self;
        let data = js.array(&[
            hooks.clone(),
            captured.clone(),
            file,
            js.get(&initial, "revision")?,
            operation,
        ])?;
        let commit = callback_with(js, &data, |js, data, _| {
            js.call(
                &js.get(&data, "0")?,
                "commitStore",
                &[
                    js.get(&data, "1")?,
                    js.get(&data, "2")?,
                    js.get(&data, "3")?,
                    js.get(&data, "4")?,
                ],
            )
        })?;
        scope
            .wait_result(js.call(hooks, "copilotEffect", &[commit, never_aborted]))
            .await?;
        outcome(js, &captured, &token)
    }
}

fn outcome<J: Js>(js: J, captured: &J::Value, token: &J::Value) -> JsResult<J> {
    let account = js.get(token, "account")?;
    freeze(
        js,
        js.record(&[
            ("location", js.get(captured, "label")?),
            ("login", js.opt_get(&account, "login")?),
            ("accountId", js.opt_get(&js.get(token, "account")?, "id")?),
            ("scope", js.get(token, "scope")?),
        ])?,
    )
}

fn credential<J: Js>(js: J, hooks: &J::Value, options: &J::Value, token: &J::Value) -> JsResult<J> {
    let github = js.record(&[("token", js.get(token, "accessToken")?)])?;
    for key in device::OPTIONAL_FIELDS {
        copy_optional(js, token, &github, key)?;
    }
    let file = js.record(&[("version", js.number(f64::from(device::VERSION))), ("github", github)])?;
    copy_optional(js, token, &file, "account")?;
    js.define(&file, "clientId", &client_id(js, hooks, options)?)?;
    let timer = js.call(hooks, "timerOf", from_ref(options))?;
    let now = js.call(&timer, "now", &[])?;
    let timestamp = js.call(&js.new_instance("Date", &[now])?, "toISOString", &[])?;
    js.define(&file, "obtainedAt", &timestamp)?;
    Ok(file)
}

fn copy_optional<J: Js>(js: J, input: &J::Value, output: &J::Value, key: &str) -> JsResult<J, ()> {
    if !js.is_undefined(&js.get(input, key)?) {
        js.set(output, key, &js.get(input, key)?)?;
    }
    Ok(())
}

fn client_id<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    default(js, js.get(options, "clientId")?, || js.get(hooks, "clientId"))
}
