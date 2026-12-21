use super::{
    INVALID_INFO, INVALID_OUTPUT, Metadata,
    values::{array_copy, nullish, number},
};
use crate::{
    js_glue::{Js, JsResult},
    model_limits::{default_output, token_limit_exceeded},
};

impl<J: Js> Metadata<J> {
    pub(super) fn default_output(&self, info: &J::Value, defaults: &J::Value, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let requested = nullish(js, js.get_static(info, "defaultMaxTokens")?, || {
            js.get_static(defaults, "maxTokens")
        })?;
        if js.is_undefined(&requested) {
            return Ok(requested);
        }
        let has_ceiling = !js.is_undefined(&js.get_static(info, "maxOutputTokens")?);
        let ceiling = if has_ceiling {
            js.get_static(info, "maxOutputTokens")?
        } else {
            js.undefined()
        };
        let requested = number(js, requested)?;
        let ceiling = if has_ceiling {
            number(js, ceiling)?
        } else {
            f64::INFINITY
        };
        let has_context = !js.is_undefined(&context);
        let window = if has_context {
            number(js, context)?
        } else {
            f64::INFINITY
        };
        let cap = default_output(requested, ceiling, window);
        Ok(if cap == f64::INFINITY && has_context {
            js.undefined()
        } else {
            js.number(cap)
        })
    }

    pub(super) fn resolve_call(&self, config: &J::Value, info: &J::Value, defaults: &J::Value) -> JsResult<J> {
        let js = self.js;
        let effort = js.get_static(config, "reasoningEffort")?;
        let overridden = !js.is_undefined(&js.get_static(config, "contextWindow")?);
        self.resolve_context([config, info, defaults], effort, overridden)
    }

    pub(super) fn resolve_context(
        &self,
        [config, info, defaults]: [&J::Value; 3],
        effort: J::Value,
        overridden: bool,
    ) -> JsResult<J> {
        let js = self.js;
        let context = if overridden && !js.is_undefined(&js.get_static(info, "context")?) {
            let context = js.object()?;
            js.spread(&context, js.get_static(info, "context")?)?;
            js.set_static(&context, "contextWindow", &js.get_static(config, "contextWindow")?)?;
            context
        } else {
            js.get_static(info, "context")?
        };
        self.validate_context(info, &context)?;
        let modalities = nullish(js, js.get_static(config, "inputModalities")?, || {
            js.get_static(info, "inputModalities")
        })?;
        let max_tokens = nullish(js, js.get_static(config, "maxTokens")?, || {
            self.default_output(info, defaults, js.opt_get_static(&context, "contextWindow")?)
        })?;
        self.validate_output(info, &context, &max_tokens)?;
        let resolved = self.call_config(config, effort, max_tokens)?;
        js.record_static(&[
            ("config", resolved),
            ("context", context),
            ("inputModalities", modalities),
        ])
    }

    pub(super) fn explicit_output(&self, info: &J::Value, requested: &J::Value) -> JsResult<J> {
        self.validate_output(info, &self.js.get_static(info, "context")?, requested)?;
        Ok(self.js.undefined())
    }

    fn call_config(&self, config: &J::Value, effort: J::Value, max_tokens: J::Value) -> JsResult<J> {
        let js = self.js;
        let result = js.record_static(&[
            ("provider", js.get_static(config, "provider")?),
            ("model", js.get_static(config, "model")?),
        ])?;
        self.optional(&result, "reasoningEffort", effort)?;
        self.copy_optional((&result, config), "temperature", false)?;
        self.copy_optional((&result, config), "topP", false)?;
        self.optional(&result, "maxTokens", max_tokens)?;
        self.copy_optional((&result, config), "stop", true)?;
        self.copy_optional((&result, config), "contextWindow", false)?;
        self.copy_optional((&result, config), "inputModalities", true)?;
        Ok(result)
    }

    fn optional(&self, target: &J::Value, key: &'static str, value: J::Value) -> JsResult<J, ()> {
        if !self.js.is_undefined(&value) {
            self.js.set(target, key, &value)?;
        }
        Ok(())
    }

    fn copy_optional(&self, values: (&J::Value, &J::Value), key: &'static str, array: bool) -> JsResult<J, ()> {
        let (target, source) = values;
        let js = self.js;
        if !js.is_undefined(&js.get_static(source, key)?) {
            let value = js.get_static(source, key)?;
            let value = if array { array_copy(js, value)? } else { value };
            js.set(target, key, &value)?;
        }
        Ok(())
    }

    fn validate_context(&self, info: &J::Value, context: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.is_undefined(context) || js.is_undefined(&js.get_static(context, "maxContextWindow")?) {
            return Ok(());
        }
        if self.exceeds_token_limit(
            js.get_static(context, "contextWindow")?,
            js.get_static(context, "maxContextWindow")?,
            false,
        )? {
            let prefix = self.model_label(info)?;
            let message = js.call(
                &prefix,
                "concat",
                &[
                    js.string(" was asked for a "),
                    js.get_static(context, "contextWindow")?,
                    js.string("-token context window, above its "),
                    js.get_static(context, "maxContextWindow")?,
                    js.string("-token technical ceiling"),
                ],
            )?;
            return Err(self.error(message, INVALID_INFO, None)?);
        }
        Ok(())
    }

    fn validate_output(&self, info: &J::Value, context: &J::Value, max_tokens: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.is_undefined(max_tokens) {
            return Ok(());
        }
        if !js.is_undefined(&js.get_static(info, "maxOutputTokens")?)
            && self.exceeds_token_limit(max_tokens.clone(), js.get_static(info, "maxOutputTokens")?, false)?
        {
            let prefix = self.model_label(info)?;
            let message = js.call(
                &prefix,
                "concat",
                &[
                    js.string(" supports at most "),
                    js.get_static(info, "maxOutputTokens")?,
                    js.string(" output tokens, received "),
                    max_tokens.clone(),
                ],
            )?;
            return Err(self.error(message, INVALID_OUTPUT, None)?);
        }
        if !js.is_undefined(context)
            && self.exceeds_token_limit(max_tokens.clone(), js.get_static(context, "contextWindow")?, true)?
        {
            let prefix = self.model_label(info)?;
            let message = js.call(
                &prefix,
                "concat",
                &[
                    js.string(" cannot reserve "),
                    max_tokens.clone(),
                    js.string(" output tokens inside its "),
                    js.get_static(context, "contextWindow")?,
                    js.string("-token combined context window"),
                ],
            )?;
            return Err(self.error(message, INVALID_OUTPUT, None)?);
        }
        Ok(())
    }

    fn exceeds_token_limit(&self, requested: J::Value, limit: J::Value, reserve_input: bool) -> JsResult<J, bool> {
        Ok(token_limit_exceeded(
            number(self.js, requested)?,
            number(self.js, limit)?,
            reserve_input,
        ))
    }

    fn model_label(&self, info: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.message(
            "model \"",
            &[
                js.get_static(info, "id")?,
                js.string("\" on route \""),
                js.get_static(info, "provider")?,
                js.string("\""),
            ],
        )
    }
}
