use super::{
    Js, JsResult, Type,
    callback::callback_with,
    promise::{Scope, promise},
};
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    let location = js.get(args, "1")?;
    let value = js.get(args, "2")?;
    let signal = js.get(args, "3")?;
    promise(js, move |scope| async move {
        let file = FileEffects {
            js,
            hooks: &hooks,
            scope: &scope,
        };
        match operation.as_str() {
            "read" => file.read(location, value, &signal).await,
            "lock" => file.lock(location).await,
            "symlink" => file.symlink(location).await,
            "prepare" => file.prepare(location, &signal).await,
            "replace" => file.replace(location, value, &signal).await,
            _ => file.with_lock(location, value, signal).await,
        }
    })
}

struct FileEffects<'a, J: Js> {
    js: J,
    hooks: &'a J::Value,
    scope: &'a Scope<J>,
}

impl<J: Js> FileEffects<'_, J> {
    fn abort(&self, signal: &J::Value) -> JsResult<J, ()> {
        self.js.opt_call(signal, "throwIfAborted", &[])?;
        Ok(())
    }

    async fn read(&self, path: J::Value, limit: J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let result = match self.open(path.clone(), Open::Read).await {
            Ok(handle) => {
                let result = self.read_open(&handle, (path, limit), signal).await;
                self.close(&handle).await?;
                result
            }
            Err(error) => Err(error),
        };
        match result {
            Ok(value) => Ok(value),
            Err(error) => self.recover(error, &["ENOENT"], js.undefined()),
        }
    }

    async fn read_open(
        &self,
        handle: &J::Value,
        (path, limit): (J::Value, J::Value),
        signal: &J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        self.abort(signal)?;
        let opened = js.call(handle, "stat", &[])?;
        let linked = js.call(self.hooks, "lstat", &[path])?;
        let both = js.call(&js.global_value("Promise")?, "all", &[js.array(&[opened, linked])?]);
        let stats = self.scope.wait_result(both).await?;
        let opened = js.get(&stats, "0")?;
        let linked = js.get(&stats, "1")?;
        let file = js.truthy(&js.call(&opened, "isFile", &[])?);
        let link = js.truthy(&js.call(&linked, "isSymbolicLink", &[])?);
        if !file
            || link
            || !js.equal(&js.get(&opened, "dev")?, &js.get(&linked, "dev")?)
            || !js.equal(&js.get(&opened, "ino")?, &js.get(&linked, "ino")?)
        {
            return invalid(js, "Codex credential path must be a stable regular file");
        }
        let limit_number = js.numeric(&limit).unwrap_or_default();
        if js.numeric(&js.get(&opened, "size")?).unwrap_or_default() > limit_number {
            return too_large(js);
        }
        let options = js.record(&[("end", limit), ("signal", signal.clone())])?;
        let stream = js.call(handle, "createReadStream", &[options])?;
        let chunks = self.scope.wait_result(js.call(&stream, "toArray", &[])).await?;
        let raw = js.call(&js.get(self.hooks, "Buffer")?, "concat", &[chunks])?;
        self.abort(signal)?;
        if js.numeric(&js.get(&raw, "byteLength")?).unwrap_or_default() > limit_number {
            return too_large(js);
        }
        js.record(&[("data", js.call(&raw, "toString", &[js.string("base64")])?)])
    }

    async fn lock(&self, location: J::Value) -> JsResult<J> {
        let js = self.js;
        let path = js.call(&location, "concat", &[js.string(".lock")])?;
        let handle = self.open(path.clone(), Open::Exclusive).await?;
        let data = js.array(&[self.hooks.clone(), path, handle])?;
        callback_with(js, &data, |js, data, _| {
            promise(js, |scope| async move {
                let hooks = js.get(&data, "0")?;
                let file = FileEffects {
                    js,
                    hooks: &hooks,
                    scope: &scope,
                };
                file.close(&js.get(&data, "2")?).await?;
                file.ignore(js.call(&hooks, "unlink", &[js.get(&data, "1")?])).await?;
                Ok(js.undefined())
            })
        })
    }

    async fn with_lock(&self, location: J::Value, task: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let value = js.object()?;
        let state = js.array(&[value.clone(), task])?;
        let invoke = callback_with(js, &state, |js, state, _| {
            promise(js, |scope| async move {
                let task = js.get(&state, "1")?;
                let result = scope.wait_result(js.invoke(&task, &js.undefined(), &[])).await?;
                js.set(&js.get(&state, "0")?, "value", &result)?;
                Ok(js.undefined())
            })
        })?;
        let pending = js.call(
            self.hooks,
            "credential",
            &[
                js.string("lock"),
                js.string("codex"),
                location,
                js.object()?,
                signal,
                invoke,
            ],
        );
        self.scope.wait_result(pending).await?;
        js.get(&value, "value")
    }

    async fn symlink(&self, path: J::Value) -> JsResult<J> {
        let js = self.js;
        match self.scope.wait_result(js.call(self.hooks, "lstat", &[path])).await {
            Ok(stat) => js.call(&stat, "isSymbolicLink", &[]),
            Err(error) => self.recover(error, &["ENOENT"], js.boolean(false)),
        }
    }

    async fn prepare(&self, directory: J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.abort(signal)?;
        let options = js.record(&[("recursive", js.boolean(true)), ("mode", js.number(448.))])?;
        let created = self
            .scope
            .wait_result(js.call(self.hooks, "mkdir", &[directory.clone(), options]))
            .await?;
        if !js.is_undefined(&created) {
            self.chmod(directory, 0o700).await?;
        }
        self.abort(signal)?;
        Ok(js.undefined())
    }

    async fn replace(&self, path: J::Value, payload: J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.abort(signal)?;
        let directory = js.call(self.hooks, "dirname", from_ref(&path))?;
        self.prepare(directory.clone(), signal).await?;
        self.reject_symlink(path.clone()).await?;
        let name = js.call(
            &js.string(".auth-"),
            "concat",
            &[
                js.get(self.hooks, "pid")?,
                js.string("-"),
                js.call(self.hooks, "randomUUID", &[])?,
                js.string(".tmp"),
            ],
        )?;
        let temporary = js.call(self.hooks, "join", &[directory.clone(), name])?;
        let result = self
            .replace_prepared((path, &temporary, directory), payload, signal)
            .await;
        if result.is_err() {
            self.ignore(js.call(self.hooks, "unlink", &[temporary])).await?;
        }
        result
    }

    async fn replace_prepared(
        &self,
        (path, temporary, directory): (J::Value, &J::Value, J::Value),
        payload: J::Value,
        signal: &J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let handle = self.open(temporary.clone(), Open::Exclusive).await?;
        let write = self.write(&handle, payload, signal).await;
        if write.is_err() {
            self.close(&handle).await?;
        }
        write?;
        self.abort(signal)?;
        self.chmod(temporary.clone(), 0o600).await?;
        self.reject_symlink(path.clone()).await?;
        self.scope
            .wait_result(js.call(self.hooks, "rename", &[temporary.clone(), path.clone()]))
            .await?;
        self.chmod(path, 0o600).await?;
        self.sync_directory(directory).await?;
        Ok(js.undefined())
    }

    async fn write(&self, handle: &J::Value, payload: J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.abort(signal)?;
        let options = js.record(&[("encoding", js.string("utf8"))])?;
        if !js.is_undefined(signal) {
            js.define(&options, "signal", signal)?;
        }
        self.scope
            .wait_result(js.call(handle, "writeFile", &[payload, options]))
            .await?;
        self.scope.wait_result(js.call(handle, "sync", &[])).await?;
        self.scope.wait_result(js.call(handle, "close", &[])).await
    }

    async fn reject_symlink(&self, path: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.truthy(&self.symlink(path).await?) {
            let fault = js.construct(
                &js.get(self.hooks, "AgentSdkError")?,
                &[
                    js.string("Codex credential path must not be a symbolic link"),
                    js.string("INVALID_CREDENTIAL"),
                ],
            )?;
            return Err(js.throw(fault));
        }
        Ok(())
    }

    async fn sync_directory(&self, path: J::Value) -> JsResult<J> {
        let js = self.js;
        let result = match self.open(path, Open::Directory).await {
            Ok(handle) => {
                let result = self.scope.wait_result(js.call(&handle, "sync", &[])).await;
                self.close(&handle).await?;
                result
            }
            Err(error) => Err(error),
        };
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                if js.truthy(&js.get(self.hooks, "windows")?) {
                    self.recover(error, &["EISDIR", "EPERM", "EINVAL"], js.undefined())
                } else {
                    Err(error)
                }
            }
        }
    }

    async fn open(&self, path: J::Value, mode: Open) -> JsResult<J> {
        let js = self.js;
        let constants = js.get(self.hooks, "constants")?;
        let flag = |name| -> JsResult<J, i32> {
            let value = js.get(&constants, name)?;
            Ok(js
                .numeric(&value)
                .unwrap_or_default()
                .to_string()
                .parse()
                .unwrap_or_default())
        };
        let no_follow = if matches!(mode, Open::Directory) {
            0
        } else {
            flag("O_NOFOLLOW")?
        };
        let flags = match mode {
            Open::Read | Open::Directory => flag("O_RDONLY")? | no_follow,
            Open::Exclusive => flag("O_WRONLY")? | flag("O_CREAT")? | flag("O_EXCL")? | no_follow,
        };
        let mut args = vec![path, js.number(f64::from(flags))];
        if matches!(mode, Open::Exclusive) {
            args.push(js.number(384.));
        }
        self.scope.wait_result(js.call(self.hooks, "open", &args)).await
    }

    async fn chmod(&self, path: J::Value, mode: u32) -> JsResult<J, ()> {
        self.scope
            .wait_result(
                self.js
                    .call(self.hooks, "chmod", &[path, self.js.number(f64::from(mode))]),
            )
            .await?;
        Ok(())
    }

    async fn close(&self, handle: &J::Value) -> JsResult<J, ()> {
        self.ignore(self.js.call(handle, "close", &[])).await
    }

    async fn ignore(&self, value: JsResult<J>) -> JsResult<J, ()> {
        if let Err(error) = self.scope.wait_result(value).await {
            self.js.caught(error)?;
        }
        Ok(())
    }

    fn recover(&self, error: J::Error, codes: &[&str], fallback: J::Value) -> JsResult<J> {
        let js = self.js;
        let error = js.caught(error)?;
        if let Some(code) = self.error_code(&error)?
            && codes.iter().any(|expected| js.equal(&code, &js.string(expected)))
        {
            return Ok(fallback);
        }
        Err(js.throw(error))
    }

    fn error_code(&self, error: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        if js.type_of(error) != Type::Object {
            return Ok(None);
        }
        let descriptor = js.call(
            &js.global_value("Object")?,
            "getOwnPropertyDescriptor",
            &[error.clone(), js.string("code")],
        )?;
        if js.is_undefined(&descriptor) || !js.has(&descriptor, "value")? {
            return Ok(None);
        }
        js.get(&descriptor, "value").map(Some)
    }
}

enum Open {
    Read,
    Exclusive,
    Directory,
}

fn invalid<J: Js>(js: J, reason: &str) -> JsResult<J> {
    js.record(&[("invalid", js.string(reason))])
}

fn too_large<J: Js>(js: J) -> JsResult<J> {
    invalid(js, "Codex credential file exceeds the 1 MiB limit")
}
