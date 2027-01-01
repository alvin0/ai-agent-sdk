use crate::composition::login::enrollment::{Enrollment, Renewal, enroll};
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
            "codexBrowserLogin" => login.authorize(store, options, (extra, true)).await,
            "codexDeviceLogin" => login.authorize(store, options, (extra, false)).await,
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
        let mode = if js.equal(&js.get(&options, "refreshIfNeeded")?, &js.boolean(false)) {
            Renewal::Never
        } else {
            Renewal::IfNeeded
        };
        if mode.rotate(
            || Ok(!js.is_undefined(&js.get(&snapshot, "file")?)),
            || Ok::<_, J::Error>(js.truthy(&js.call(hooks, "shouldRefresh", &[js.get(&snapshot, "file")?])?)),
        )? {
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

enum Grant<T> {
    Callback { code: T, auth: T },
    Device(T),
}

struct Store<'s, 'a, J: Js> {
    login: &'s Login<'a, J>,
    captured: J::Value,
    operation: J::Value,
    options: J::Value,
    progress: J::Value,
}

impl<J: Js> Login<'_, J> {
    async fn authorize(&self, store: J::Value, options: J::Value, (extra, browser): (J::Value, bool)) -> JsResult<J> {
        let js = self.js;
        let code = if browser {
            let auth = js.get(&extra, "0")?;
            let callback = js.get(&extra, "1")?;
            let code = js.call(self.hooks, "authorizationCodeFrom", &[auth.clone(), callback])?;
            Some(Grant::Callback { auth, code })
        } else {
            None
        };
        let captured = js.call(self.hooks, "captureCodexStore", &[store])?;
        let operation = self.operation(&options)?;
        let port = Store {
            login: self,
            captured,
            operation,
            options,
            progress: extra,
        };
        enroll(port, code).await
    }
}

impl<J: Js> Enrollment for Store<'_, '_, J> {
    type Error = J::Error;
    type Revision = J::Value;
    type Prompt = J::Value;
    type Grant = Grant<J::Value>;
    type Credential = J::Value;
    type Output = J::Value;

    async fn revision(&mut self) -> JsResult<J> {
        self.login.read(&self.captured, &self.operation).await
    }

    async fn request(&mut self) -> JsResult<J> {
        let Login { js, hooks, scope } = *self.login;
        scope
            .wait_result(js.call(hooks, "requestDeviceCode", from_ref(&self.options)))
            .await
    }

    async fn present(&mut self, code: &J::Value) -> JsResult<J, ()> {
        let Login { js, hooks, scope } = *self.login;
        let notify = progress_prompt(js, self.progress.clone(), code.clone())?;
        scope
            .wait_result(js.call(hooks, "effect", &[js.string("devicePrompt"), notify]))
            .await?;
        Ok(())
    }

    async fn poll(&mut self, code: J::Value) -> JsResult<J, Self::Grant> {
        let Login { js, hooks, scope } = *self.login;
        let args = [code, self.options.clone(), self.progress.clone()];
        scope
            .wait_result(js.call(hooks, "pollForAuthorization", &args))
            .await
            .map(Grant::Device)
    }

    async fn issue(&mut self, grant: Self::Grant) -> JsResult<J> {
        let Login { js, hooks, scope } = *self.login;
        let args = match grant {
            Grant::Device(grant) => vec![grant, self.options.clone()],
            Grant::Callback { auth, code } => {
                let values = js.record(&[
                    ("authorizationCode", code),
                    ("codeVerifier", js.get(&auth, "codeVerifier")?),
                ])?;
                vec![values, self.options.clone(), js.get(&auth, "redirectUri")?]
            }
        };
        scope.wait_result(js.call(hooks, "exchangeCodeForTokens", &args)).await
    }

    async fn commit(self, tokens: J::Value, expected: J::Value) -> JsResult<J> {
        self.login
            .persist((self.captured, self.operation), expected, tokens)
            .await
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
