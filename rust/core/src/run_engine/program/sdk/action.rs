//! A sequential program whose synchronous arguments and success checks belong to the application.
use super::{ChildPort, CodeModeBridge, CodeModeError, ProgramPolicy, ProgramStart, Result, fusion};
use crate::run_engine::agent::{Cancel, Error, ToolSchema};
use serde_json::Value;
use std::sync::Arc;

type Map = dyn Fn(&Value, &[Value]) -> std::result::Result<Value, Error> + Send + Sync;
type Predicate = dyn Fn(&Value) -> std::result::Result<bool, Error> + Send + Sync;

/// One child of a fusion. Only successful child values are available to later argument callbacks.
#[derive(Clone)]
pub struct ActionFusionStep {
    name: String,
    arguments: Arc<Map>,
    accept: Option<Arc<Predicate>>,
}

impl ActionFusionStep {
    /// Map the parent arguments and completed values to one child invocation. All successful results pass by default.
    pub fn new(
        name: impl Into<String>,
        arguments: impl Fn(&Value, &[Value]) -> std::result::Result<Value, Error> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            arguments: Arc::new(arguments),
            accept: None,
        }
    }
    /// Stop after a child whose result fails this check. Its completed value stays in the result.
    pub fn accept(mut self, test: impl Fn(&Value) -> std::result::Result<bool, Error> + Send + Sync + 'static) -> Self {
        self.accept = Some(Arc::new(test));
        self
    }
}

/// A checked action program. Each invocation starts at the first step with no prior results.
#[derive(Clone)]
pub struct Fusion {
    policy: ProgramPolicy,
    steps: Arc<[ActionFusionStep]>,
}

impl Fusion {
    /// Authorize precisely the listed names. The number of steps bounds the number of calls.
    pub fn new(schema: ToolSchema, steps: impl IntoIterator<Item = ActionFusionStep>) -> Result<Self> {
        let steps: Arc<[ActionFusionStep]> = steps.into_iter().take(usize::from(fusion::MAX) + 1).collect();
        let invalid = |message| CodeModeError::new("INVALID_GRANT", message);
        let plan = fusion::checked(&schema.name, steps.iter().map(|step| step.name.as_str())).map_err(invalid)?;
        Ok(Self {
            steps,
            policy: ProgramPolicy::action(schema, plan)?,
        })
    }

    /// Registration of this parent tool and its exact grant.
    pub fn policy(&self) -> &ProgramPolicy {
        &self.policy
    }

    /// Reported to the model if a fusion was installed without its grant.
    pub fn unmounted(&self) -> Error {
        let failure = fusion::grant_required();
        Error::Tool {
            code: failure.code,
            message: failure.message,
        }
    }
    /// Invoke children through the current turn. No implicit retry or rollback.
    pub async fn invoke(&self, start: ProgramStart, input: (Value, Cancel), port: &mut dyn ChildPort) -> Result<Value> {
        let (arguments, signal) = input;
        let mut driver = Driver {
            arguments,
            signal,
            bridge: start.bridge(port),
        };
        fn named(step: &ActionFusionStep) -> (String, ActionFusionStep) {
            (step.name.clone(), step.clone())
        }
        let steps = self.steps.iter().map(named);
        let report = fusion::run(steps, &mut driver).await?;
        serde_json::to_value(report).map_err(|_| CodeModeError::internal())
    }
}

struct Driver<'a> {
    arguments: Value,
    signal: Cancel,
    bridge: CodeModeBridge<'a>,
}
impl fusion::Effects<ActionFusionStep, String> for Driver<'_> {
    type Value = Value;
    type Error = CodeModeError;
    fn text(&self, text: &'static str) -> String {
        text.to_owned()
    }
    fn before(&self) -> Result<()> {
        if self.signal.reason().is_some() {
            Err(CodeModeError::aborted())
        } else {
            Ok(())
        }
    }
    fn arguments(&self, step: &ActionFusionStep, previous: &[Value]) -> Result<Option<Value>> {
        Ok((step.arguments)(&self.arguments, previous).ok())
    }
    async fn call(
        &mut self,
        name: &String,
        args: Value,
    ) -> Result<std::result::Result<Value, fusion::Failure<String>>> {
        Ok(self
            .bridge
            .call(name, args, false)
            .await
            .map(|result| result.value)
            .map_err(|error| fusion::Failure {
                code: error.code,
                message: error.message,
            }))
    }
    fn accept(&self, step: &ActionFusionStep, value: &Value) -> Result<Option<bool>> {
        Ok(step.accept.as_ref().map(|test| test(value).unwrap_or(false)))
    }
}
