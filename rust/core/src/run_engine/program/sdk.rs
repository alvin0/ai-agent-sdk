//! A single standalone invocation using the session's admission port and retained store.
mod action;
mod bridge;
pub(crate) mod fusion;
mod mcp;
pub use action::{ActionFusionStep, Fusion};
mod policy;
mod scope;
use super::{
    Closed, catalog, context,
    exposure::{Exposure, Grant, Selector, ToolFacts},
    port::{Admit, Port},
    retained::{self, Definition, Store},
    runtime,
};
use crate::code_mode::{CodeModeError, CodeModeLimits, CodeModeRunResult, ProgramInvocation, ProgramOutput, ToolUsage};
use crate::run_engine::{
    agent::{Cancel, Error, Tool, ToolContext},
    protocol::ToolId,
};
pub use bridge::{ChildCall, ChildPort, CodeModeBridge, ProgramStart};
pub use catalog::SchemaKind;
pub use mcp::McpProgram;
pub use policy::ProgramPolicy;
pub use scope::{ProgramExposure, ProgramScope, ProgramSelector};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, sync::Arc};

type Result<T> = std::result::Result<T, CodeModeError>;
type Children = BTreeMap<String, (Definition, Arc<dyn Tool>, ChildAccess)>;

/// A tool visible to the isolated program. The executor cannot acquire the host callback.
#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct ProgramTool(pub(in crate::run_engine) catalog::Descriptor);
impl ProgramTool {
    /// Name accepted by the bridge.
    pub fn name(&self) -> &str {
        &self.0.name
    }
    /// Description supplied at registration.
    pub fn description(&self) -> &str {
        &self.0.description
    }
    /// How the bridge checks the result. Unknown if the tool declared no schema.
    pub fn output(&self) -> SchemaKind {
        self.0.output
    }

    /// The supported schema, if any. Unsupported declarations do not imply validation.
    pub fn output_schema(&self) -> Option<&Value> {
        self.0.output_schema.as_deref()
    }

    /// Input JSON schema.
    pub fn parameters(&self) -> &Value {
        &self.0.parameters
    }
}

/// A captured invocation with exactly the tools it may call.
pub struct CodeModeRequest {
    /// Model-supplied program.
    pub code: String,
    /// Optional trusted prelude.
    pub prelude: Option<String>,
    /// Tools in grant order.
    pub catalog: Vec<ProgramTool>,
    /// Host and guest limits.
    pub limits: CodeModeLimits,
    /// Cancellation shared with child tools.
    pub signal: Cancel,
}

/// Supply an isolated executor. Enforce CPU and memory limits in the guest,
/// and stop the guest when cancelled or when the returned future is dropped.
pub trait CodeModeExecutor: Send + Sync {
    /// How descriptors describe the guest's tool calls. Defaults to asynchronous calls.
    fn call_style(&self) -> crate::code_mode::CallStyle {
        crate::code_mode::CallStyle::Async
    }

    /// Execute one program. The bridge is its only tool capability.
    fn execute(
        &self,
        request: CodeModeRequest,
        bridge: &mut CodeModeBridge<'_>,
    ) -> impl Future<Output = CodeModeRunResult> + Send;
}

/// A checked immutable grant list shared by standalone program invocations.
pub struct ProgramGrant {
    children: Children,
    catalog: Vec<ProgramTool>,
    maximum: u16,
    limits: CodeModeLimits,
    prelude: Option<String>,
}

fn config() -> CodeModeError {
    CodeModeError::new("INVALID_GRANT", "invalid program grant")
}

impl ProgramGrant {
    /// Capture the allowed child descriptors once, in grant order.
    pub fn compile(
        tools: Vec<(Arc<dyn Tool>, ChildAccess)>,
        maximum: u16,
        limits: CodeModeLimits,
        prelude: Option<String>,
    ) -> Result<Self> {
        limits.check()?;
        let mut children = Children::new();
        let mut facts = Vec::new();
        let mut allow = Vec::new();
        for (tool, access) in tools {
            let schema = tool.schema();
            let output_schema = tool.output_schema();
            let name = schema.name;
            let check = crate::tool::definition::admit_tool(&name, &schema.description, None, None);
            if check < 0.0 || !schema.parameters.is_object() || children.contains_key(&name) {
                return Err(config());
            }
            let id = u32::try_from(children.len()).map_err(|_| config())?;
            children.insert(
                name.clone(),
                (
                    Definition {
                        tool: ToolId(id),
                        generation: 0,
                    },
                    tool,
                    access,
                ),
            );
            allow.push(Selector::Tool { name: name.clone() });
            facts.push(ToolFacts {
                name,
                source: None,
                generated: false,
                generation: 0,
                context: false,
                description: schema.description,
                parameters: Arc::new(schema.parameters),
                output_schema,
            });
        }
        let catalog = Self::catalog(allow, &facts, maximum)?;
        if catalog.len() != children.len() {
            return Err(config());
        }
        Ok(Self {
            children,
            catalog,
            maximum,
            limits,
            prelude,
        })
    }

    fn catalog(allow: Vec<Selector>, facts: &[ToolFacts], maximum: u16) -> Result<Vec<ProgramTool>> {
        let name = crate::code_mode::DEFAULT_TOOL_NAME;
        let grant = Grant {
            tool: name.into(),
            code_only: false,
            max_calls: maximum,
            allow,
            constraints: vec![],
            inherited_hidden: None,
        };
        let scopes = Exposure::compile(vec![grant], &[]).map_err(|_| config())?;
        let granted = scopes.grants(name, facts).ok_or_else(config)?;
        let context::Input::Render { tools } = catalog::context_input(granted) else {
            return Err(config());
        };
        Ok(tools.into_iter().map(ProgramTool).collect())
    }

    /// Execution time ceiling for the host.
    pub fn limits(&self) -> CodeModeLimits {
        self.limits
    }

    /// Execute the grant using a host-supplied unique seed and epoch clock in milliseconds.
    pub async fn execute(
        &self,
        invocation: ProgramInvocation,
        executor: &impl CodeModeExecutor,
        host: (String, &(dyn Fn() -> u64 + Sync)),
    ) -> Result<ProgramOutput> {
        self.limits.admit(&invocation.code)?;
        let request = CodeModeRequest {
            code: invocation.code.clone(),
            catalog: self.catalog.clone(),
            limits: self.limits,
            signal: invocation.signal.clone(),
            prelude: self.prelude.clone(),
        };
        let port = Port::new(self.maximum, self.children.keys().cloned()).map_err(|_| config())?;
        let store = Store::new(runtime::retention_limits().map_err(|_| config())?, host.0);
        let mut bridge = CodeModeBridge::local(Standalone {
            invocation,
            children: &self.children,
            catalog: &self.catalog,
            port,
            store,
            now: host.1,
            sources: BTreeMap::new(),
        });
        let result = executor.execute(request, &mut bridge).await;
        crate::code_mode::contract::complete(result, self.limits, &bridge.usage, false)
    }
}

/// The outcome of a child tool call after admission.
pub struct NestedToolResult {
    /// Finalized child value.
    pub value: Value,
    /// Output validation status.
    pub schema: NestedSchema,
    /// Handle when retention succeeded.
    pub handle: Option<String>,
    /// Refusal reason when requested retention could not be fulfilled.
    pub retain_refused: Option<RetainRefused>,
}

/// Validation applied to the JSON output of a child.
#[derive(Serialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum NestedSchema {
    /// Child tool did not advertise a result schema.
    Unchecked,
    /// Value matched the declared result schema.
    Validated,
}

/// Why a retained entry could not be stored.
#[derive(Serialize, Debug)]
#[serde(transparent)]
pub struct RetainRefused(retained::Refused);

use crate::code_mode::{NestedLoadResult, Provenance};
/// The executor's borrowed port. Only one child may be in flight.
struct Standalone<'a> {
    children: &'a Children,
    catalog: &'a [ProgramTool],
    invocation: ProgramInvocation,
    port: Port<String>,
    store: Store,
    sources: BTreeMap<String, Definition>,
    now: &'a (dyn Fn() -> u64 + Sync),
}

/// Terminal refusal for a cancelled program.
pub fn cancelled() -> CodeModeError {
    let (code, message) = Closed::Cancelled.refusal();
    CodeModeError::new(code, message)
}

impl Standalone<'_> {
    async fn request(&mut self, name: &str, args: Value, retain: bool) -> Result<NestedToolResult> {
        if self.invocation.signal.reason().is_some() {
            return Err(cancelled());
        }
        let child = match self.port.request(&name.to_owned(), name) {
            Admit::Refuse { code, message } => return Err(CodeModeError::new(code, message)),
            Admit::Execute(child) => child,
        };
        let packet = json!({"kind":"json","value":args}).to_string();
        let input: super::work::Arguments<'_> = serde_json::from_str(&packet).map_err(|_| CodeModeError::internal())?;
        if input.valid().is_none() {
            self.port.settled(child).map_err(|_| CodeModeError::internal())?;
            return Err(CodeModeError::new(
                crate::agent_loop::program_constants::INVALID_ARGUMENTS,
                "tool arguments must be JSON within the size limit",
            ));
        }
        let number = self.port.dispatch(child).map_err(|_| CodeModeError::internal())?;
        let call_id = format!("{}:{number}", self.invocation.call_id);
        let result = self.invoke(name, args, &call_id).await;
        self.port.settled(child).map_err(|_| CodeModeError::internal())?;
        let (source, value) = result?;
        let schema = self
            .catalog
            .iter()
            .find(|tool| tool.name() == name)
            .and_then(ProgramTool::output_schema)
            .and_then(crate::tool_output::schema_tree::captured::Schema::capture);
        let retention = retain.then(|| super::result::Retention {
            source: super::result::Source {
                owner: ToolId(0),
                tool: source,
                name: name.into(),
                child: call_id,
                parent: self.invocation.call_id.clone(),
            },
            at: (self.now)(),
        });
        let output = super::result::structured(value, (name, schema.as_ref()), retention.zip(Some(&mut self.store)))
            .map_err(|_| CodeModeError::internal())?;
        if let Some(handle) = output.retained_handle() {
            self.sources.insert(handle.clone(), source);
        }
        output.outcome()
    }

    async fn invoke(&self, name: &str, args: Value, call_id: &str) -> Result<(Definition, Value)> {
        let (source, tool, access) = self.children.get(name).ok_or_else(CodeModeError::internal)?;
        access.authorize(name)?;
        let context = ToolContext {
            logger: None,
            call_id: call_id.into(),
            turn: self.invocation.turn,
            step: self.invocation.step,
            cancel: self.invocation.signal.clone(),
            parent_call_id: Some(self.invocation.call_id.clone()),
        };
        let error = |e| match e {
            Error::Tool { code, message } => CodeModeError::new(code, message),
            _ => CodeModeError::new("TOOL_FAILED", "child tool failed"),
        };
        let body = tool.prepare(args, context).map_err(error)?.body;
        let value = body.await.map_err(error)?;
        Ok((*source, value))
    }

    /// Load a value retained by this program. Handles expire and cannot cross invocation boundaries.
    fn load(&mut self, handle: &str) -> Result<NestedLoadResult> {
        if self.port.is_stopped() {
            let (code, message) = super::closed::NOTHING_RETAINED;
            return Err(CodeModeError::new(code, message));
        }
        let authority = (ToolId(0), self.sources.get(handle).copied());
        let row = self.store.load(handle, authority, (self.now)()).map_err(|cause| {
            let (code, message) = super::activation::unavailable(cause);
            CodeModeError::new(code, message)
        })?;
        let p = &row.provenance;
        let value = serde_json::from_str(row.value.get()).map_err(|_| CodeModeError::internal())?;
        Ok(NestedLoadResult {
            value,
            schema: NestedSchema::Unchecked,
            provenance: Provenance {
                tool_name: p.tool_name.clone(),
                call_id: p.call_id.clone(),
                parent_call_id: p.parent_call_id.clone(),
                stored_at: p.stored_at,
            },
        })
    }
}

/// Required policy check for a granted child. The standalone port has no approval broker.
#[derive(Clone, Copy, Debug)]
pub enum ChildAccess {
    /// No review or authorization is required for this tool.
    Unconditional,
    /// A policy must supply permission before this tool can run.
    Permission,
    /// An explicit answer is required before execution.
    Approval,
}

impl ChildAccess {
    pub(crate) fn authorize(self, name: &str) -> Result<()> {
        use crate::run_engine::authorization::{Authorization, Before, Effect};
        let args = serde_json::from_value(json!(0)).map_err(|_| CodeModeError::internal())?;
        let mut gate = Authorization::new(name.into(), args, Vec::new(), (false, false));
        gate.start().map_err(|_| CodeModeError::internal())?;
        let answer = match self {
            Self::Unconditional => Before::Allow,
            Self::Permission | Self::Approval => Before::Ask {
                reason: None,
                kept: false,
            },
        };
        match gate.before(answer) {
            Ok(Effect::Allowed { .. }) => Ok(()),
            Ok(Effect::Declined { reason }) => Err(CodeModeError::new("TOOL_DENIED", reason)),
            _ => Err(CodeModeError::internal()),
        }
    }
}

impl From<retained::Refused> for RetainRefused {
    fn from(reason: retained::Refused) -> Self {
        Self(reason)
    }
}

impl From<catalog::Descriptor> for ProgramTool {
    fn from(value: catalog::Descriptor) -> Self {
        Self(value)
    }
}
