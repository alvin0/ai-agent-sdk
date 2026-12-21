use crate::js_glue::{
    Js, JsResult,
    promise::{Scope, promise},
};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let [store, options, extra] = args;
    let method = method.to_owned();
    promise(js, move |scope| async move {
        let login = Login {
            js,
            hooks: &hooks,
            scope: &scope,
        };
        match method.as_str() {
            "codexBrowserLogin" => login.browser(store, options, extra).await,
            "codexDeviceLogin" => login.device(store, options, extra).await,
            _ => login.tokens(store, options, method == "codexRefreshTokens").await,
        }
    })
}

struct Login<'a, J: Js> {
    js: J,
    hooks: &'a J::Value,
    scope: &'a Scope<J>,
}

impl<J: Js> Login<'_, J> {
    async fn browser(&self, store: J::Value, options: J::Value, extra: J::Value) -> JsResult<J> {
        let Self { js, hooks, scope } = *self;
        let auth = js.get(&extra, "0")?;
        let callback = js.get(&extra, "1")?;
        let code = js.call(hooks, "authorizationCodeFrom", &[auth.clone(), callback])?;
        let captured = js.call(hooks, "captureCodexStore", &[store])?;
        let operation = self.operation(&options)?;
        let initial = self.read(&captured, &operation).await?;
        let grant = js.record(&[
            ("authorizationCode", code),
            ("codeVerifier", js.get(&auth, "codeVerifier")?),
        ])?;
        let redirect = js.get(&auth, "redirectUri")?;
        let tokens = scope
            .wait_result(js.call(hooks, "exchangeCodeForTokens", &[grant, options, redirect]))
            .await?;
        self.persist((captured, operation), initial, tokens).await
    }

    async fn device(&self, store: J::Value, options: J::Value, extra: J::Value) -> JsResult<J> {
        let Self { js, hooks, scope } = *self;
        let captured = js.call(hooks, "captureCodexStore", &[store])?;
        let operation = self.operation(&options)?;
        let initial = self.read(&captured, &operation).await?;
        let code = scope
            .wait_result(js.call(hooks, "requestDeviceCode", from_ref(&options)))
            .await?;
        let notify = progress_prompt(js, extra.clone(), code.clone())?;
        scope
            .wait_result(js.call(hooks, "effect", &[js.string("devicePrompt"), notify]))
            .await?;
        let grant = scope
            .wait_result(js.call(hooks, "pollForAuthorization", &[code, options.clone(), extra]))
            .await?;
        let tokens = scope
            .wait_result(js.call(hooks, "exchangeCodeForTokens", &[grant, options]))
            .await?;
        self.persist((captured, operation), initial, tokens).await
    }

    async fn tokens(&self, store: J::Value, options: J::Value, refresh: bool) -> JsResult<J> {
        let Self { js, hooks, scope } = *self;
        let operation = self.operation(&options)?;
        if refresh {
            return scope
                .wait_result(js.call(hooks, "refreshCodexTokensWithOperation", &[store, options, operation]))
                .await;
        }
        let signal = js.get(&operation, "signal")?;
        js.call(&signal, "throwIfAborted", &[])?;
        let captured = js.call(hooks, "captureCodexStore", &[store])?;
        let snapshot = self.read(&captured, &operation).await?;
        js.call(&signal, "throwIfAborted", &[])?;
        let file = js.get(&snapshot, "file")?;
        let tokens = js.call(hooks, "requireTokens", &[file.clone(), js.get(&captured, "label")?])?;
        if !js.equal(&js.get(&options, "refreshIfNeeded")?, &js.boolean(false))
            && !js.is_undefined(&js.get(&snapshot, "file")?)
            && js.truthy(&js.call(hooks, "shouldRefresh", &[js.get(&snapshot, "file")?])?)
        {
            let facts = js.array(&[js.get(&captured, "kind")?, js.get(&options, "requireVersionedRefresh")?])?;
            js.call(hooks, "policy", &[js.string("versionedRefresh"), facts])?;
            return js.call(
                hooks,
                "refreshCodexTokensWithOperation",
                &[js.get(&captured, "store")?, options, operation, snapshot],
            );
        }
        Ok(tokens)
    }

    fn operation(&self, options: &J::Value) -> JsResult<J> {
        self.js
            .call(self.hooks, "credentialOperation", &[self.js.get(options, "signal")?])
    }

    async fn read(&self, captured: &J::Value, operation: &J::Value) -> JsResult<J> {
        self.scope
            .wait_result(
                self.js
                    .call(self.hooks, "readStore", &[captured.clone(), operation.clone()]),
            )
            .await
    }

    async fn persist(
        &self,
        (captured, operation): (J::Value, J::Value),
        initial: J::Value,
        tokens: J::Value,
    ) -> JsResult<J> {
        let Self { js, hooks, scope } = *self;
        let revision = js.get(&initial, "revision")?;
        let file = js.call(hooks, "authFileFor", from_ref(&tokens))?;
        scope
            .wait_result(js.call(
                hooks,
                "commitStore",
                &[captured.clone(), file.clone(), revision, operation],
            ))
            .await?;
        let claims = js.call(hooks, "readJwtClaims", &[js.get(&tokens, "id_token")?])?;
        let id = js.opt_get(&js.get(&file, "tokens")?, "account_id")?;
        js.record(&[
            ("location", js.get(&captured, "label")?),
            ("email", js.opt_get(&claims, "email")?),
            ("accountId", if js.nullish(&id) { js.undefined() } else { id }),
            ("planType", js.opt_get(&claims, "planType")?),
        ])
    }
}

fn progress_prompt<J: Js>(js: J, progress: J::Value, payload: J::Value) -> JsResult<J> {
    js.function(move |_| {
        if let Err(error) = js.opt_call(&progress, "onPrompt", from_ref(&payload)) {
            js.caught(error)?;
        }
        Ok(js.undefined())
    })
}
