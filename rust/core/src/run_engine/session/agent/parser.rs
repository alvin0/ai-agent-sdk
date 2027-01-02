//! Synchronous schema adapters and the single checked value owned by one invocation.
use super::{Error, OutputFormat, Packet};
use crate::run_engine::{Completion, EffectId};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::sync::Arc;

/// A provider-facing JSON Schema paired with a synchronous application parser.
/// Clone the schema to install the same parser on independent invocations.
pub struct RuntimeSchema<I, T> {
    schema: Arc<Value>,
    parse: Arc<dyn Fn(I) -> Result<T, Error> + Send + Sync>,
}

impl<I, T> Clone for RuntimeSchema<I, T> {
    fn clone(&self) -> Self {
        Self {
            schema: self.schema.clone(),
            parse: self.parse.clone(),
        }
    }
}

impl<I, T> RuntimeSchema<I, T> {
    /// Capture an application parser. The schema and name are checked when installed.
    pub fn new(schema: Value, parse: impl Fn(I) -> Result<T, Error> + Send + Sync + 'static) -> Self {
        Self {
            schema: Arc::new(schema),
            parse: Arc::new(parse),
        }
    }

    /// Schema advertised to the provider.
    pub fn json_schema(&self) -> &Value {
        &self.schema
    }

    /// Transform a decoded value. A rejected value fails the model response.
    pub fn parse(&self, value: I) -> Result<T, Error> {
        (self.parse)(value)
    }
}

pub(super) type Parsed = Arc<dyn std::any::Any + Send + Sync>;
type Parse = dyn Fn(&str) -> Result<Option<Parsed>, ()> + Send + Sync;

impl super::Response {
    /// Borrow the value produced by the installed parser. Absent for plain validators or a different output type.
    pub fn structured_output<T: 'static>(&self) -> Option<&T> {
        self.structured_output.as_deref()?.downcast_ref()
    }
}

/// Run-local output receipt. Empty until the model returns a valid structured answer.
pub struct OutputCheck {
    parse: Box<Parse>,
    value: Option<Parsed>,
}

impl OutputCheck {
    /// Accept or reject a decoded answer without replacing the model text.
    pub fn validate<T: DeserializeOwned>(test: impl Fn(&T) -> bool + Send + Sync + 'static) -> Self {
        let parse = move |text: &str| {
            let item = serde_json::from_str::<T>(text).map_err(|_| ())?;
            test(&item).then_some(None).ok_or(())
        };
        Self {
            parse: Box::new(parse),
            value: None,
        }
    }

    /// Prepare a named structured reply. The name is required. The parser is invoked on final JSON only.
    pub fn structured<
        I: DeserializeOwned + 'static,
        T: serde::Serialize + DeserializeOwned + PartialEq + Send + Sync + 'static,
    >(
        name: String,
        schema: RuntimeSchema<I, T>,
    ) -> (OutputFormat, Self) {
        let format = OutputFormat::JsonSchema {
            name,
            schema: schema.schema.clone(),
        };
        let parse = move |text: &str| {
            let input = serde_json::from_str::<I>(text).map_err(|_| ())?;
            let parsed = schema.parse(input).map_err(|_| ())?;
            // The returned value must survive a JSON round trip, including optional and nullable fields.
            let copy = serde_json::to_value(&parsed).and_then(serde_json::from_value::<T>).ok();
            let output: Parsed =
                Arc::new(crate::run_engine::ModelStage::parser_result(copy.filter(|v| *v == parsed)).map_err(|_| ())?);
            Ok(Some(output))
        };
        (
            format,
            Self {
                parse: Box::new(parse),
                value: None,
            },
        )
    }

    /// Handle one validation effect. JSON null is a valid structured value.
    pub fn check(&mut self, id: EffectId, text: &str) -> Completion {
        let parsed = (self.parse)(text);
        let valid = parsed.is_ok();
        self.value = parsed.ok().flatten();
        Completion::OutputValidated { id, valid }
    }

    /// Attach the checked value to this run's public reply after successful settlement.
    pub fn publish(&mut self, packet: &mut Packet) {
        if let Some(end) = packet.end.as_mut()
            && let Ok(response) = &mut end.result
        {
            response.structured_output = self.value.take();
        }
    }
}
