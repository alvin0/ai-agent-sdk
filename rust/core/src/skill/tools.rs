//! The model's load, search and resource read tools share one catalog.
mod kind;
pub(crate) use kind::{Denied, Kind};

use super::{
    AgentSkillOptions,
    provider::RuntimeSkillCatalog,
    render,
    resources::{self, Arguments, Reader, ResourceRequest},
    sdk::{Skill, SkillCatalog, SkillError, SkillSummary},
    tool_options,
};
use crate::run_engine::{
    ToolMode,
    agent::{Error, PreparedTool, Tool, ToolContext, ToolSchema},
    execution::ToolMetadata,
};
use serde_json::{Value, json};

/// One set of controls per conversation. Cloning the handle shares its activations.
#[derive(Clone)]
pub struct SkillTools {
    catalog: RuntimeSkillCatalog,
    options: AgentSkillOptions,
}

/// A model control bound to the catalog that issued it. Obtain with [SkillTools::definitions].
#[derive(Clone)]
pub struct SkillTool {
    tools: SkillTools,
    kind: Kind,
}

impl SkillTools {
    /// Bind an existing catalog. Its admission limits and active definitions are preserved.
    pub fn new(catalog: SkillCatalog, options: AgentSkillOptions) -> Result<Self, SkillError> {
        options.validate()?;
        Ok(Self {
            catalog: RuntimeSkillCatalog::inline(catalog),
            options,
        })
    }

    /// Admit definitions using the same discovery limits as an agent.
    pub fn from_skills(
        skills: impl IntoIterator<Item = Skill>,
        options: AgentSkillOptions,
    ) -> Result<Self, SkillError> {
        options.validate()?;
        let catalog = SkillCatalog::with_limits(skills, options.max_skills, options.max_discovery_bytes)?;
        Ok(Self {
            catalog: RuntimeSkillCatalog::inline(catalog),
            options,
        })
    }

    /// Bind the model tools to an existing runtime catalog. Discover it before rendering the first prompt.
    pub fn for_catalog(catalog: RuntimeSkillCatalog, options: AgentSkillOptions) -> Result<Self, SkillError> {
        options.validate()?;
        Ok(Self::validated(catalog, options))
    }

    pub(crate) fn validated(catalog: RuntimeSkillCatalog, options: AgentSkillOptions) -> Self {
        Self { catalog, options }
    }

    /// Return load, search and read in model order. They share the same active revisions.
    pub fn definitions(&self) -> [SkillTool; 3] {
        Kind::ORDER.map(|kind| SkillTool {
            tools: self.clone(),
            kind,
        })
    }

    /// Snapshot active summaries in catalog order. Empty before the first successful load.
    pub fn activated_summaries(&self) -> Vec<SkillSummary> {
        self.catalog.activated_summaries()
    }

    async fn activate(&self, id: &str) -> Result<Value, SkillError> {
        let visible = self.catalog.invocable(id);
        Kind::Load
            .invocation(visible, false)
            .map_err(|error| SkillError(error.message(id)))?;
        let skill = Denied::loaded(
            self.catalog.activate(id).await.map_err(|e| SkillError(e.to_string()))?,
            |row| row.summary.invocation.model_invocable,
        )
        .map_err(|error| SkillError(error.message(id)))?;
        Ok(Value::String(skill.render(self.options.max_manifest_chars)))
    }
}

impl Skill {
    /// Render the complete instructions with a bounded resource manifest for the model.
    pub fn render(&self, max_manifest_chars: u32) -> String {
        let lines = self.resource_manifest.iter().map(|row| {
            let chars = row.size_chars.map(|n| n.to_string());
            let bytes = row.size_bytes.map(|n| n.to_string());
            render::resource(render::wide(&row.path), chars.as_deref(), bytes.as_deref())
        });
        let content = render::content(
            &render::wide(&self.summary.id),
            render::wide(&self.instructions),
            lines,
            usize::try_from(max_manifest_chars).unwrap_or(usize::MAX),
        );
        String::from_utf16_lossy(&content)
    }
}

struct Active<'a> {
    tools: &'a SkillTools,
    id: &'a str,
}

impl Reader for Active<'_> {
    async fn state(&self) -> Result<(Option<bool>, bool), Value> {
        let catalog = &self.tools.catalog;
        let visible = catalog.invocable(self.id);
        Ok((visible, Kind::requires_active(visible) && catalog.is_activated(self.id)))
    }
    async fn paths(&self) -> Result<Option<Vec<String>>, Value> {
        Ok(self
            .tools
            .catalog
            .activated_resources(self.id)
            .map(|rows| rows.into_iter().map(|item| item.path).collect()))
    }
    async fn read(&self, path: &str) -> Result<Option<String>, Value> {
        self.tools
            .catalog
            .read_resource(self.id, path)
            .await
            .map_err(|error| json!({"message":error.to_string()}))
    }
}

fn invalid(error: impl ToString) -> Error {
    Error::Tool {
        code: "INVALID_ARGUMENTS".into(),
        message: error.to_string(),
    }
}

fn resource_path(input: &Value, separator: Option<&str>) -> Result<Value, ()> {
    let Some(join) = separator else { return Ok(Value::Null) };
    let path = input.get("path").and_then(Value::as_str).ok_or(())?;
    let resource = match input.get("section").and_then(Value::as_str) {
        Some(title) => format!("{path}{join}{title}"),
        None => path.to_owned(),
    };
    Ok(Value::String(resource))
}

impl SkillTool {
    fn parse(&self, raw: &Value) -> Result<Value, Error> {
        let input = json!({"tool":self.kind.operation(),"object":raw.is_object()});
        tool_options::dispatch("toolArguments", &input, &mut |kind, key| {
            let field = key.as_str().and_then(|name| raw.get(name));
            Ok(if kind == "present" {
                field.is_some().into()
            } else {
                field.cloned().unwrap_or_default()
            })
        })
        .map_err(|fault| invalid(SkillError::fault(fault)))
    }

    async fn execute(&self, args: Arguments) -> Result<Value, SkillError> {
        if self.kind == Kind::Load {
            return self.tools.activate(&args.skill_id).await;
        }
        let id = args.skill_id.clone();
        let reader = Active {
            tools: &self.tools,
            id: &id,
        };
        let request = ResourceRequest::new(self.kind, args, &self.tools.options);
        resources::execute(&reader, request).await.map_err(SkillError::fault)
    }
}

impl Tool for SkillTool {
    fn schema(&self) -> ToolSchema {
        self.kind.schema(self.tools.options.operation_timeout_ms)
    }

    fn metadata(&self, args: &Value) -> Option<ToolMetadata> {
        let kind = self.kind;
        Some(ToolMetadata::new(self.parse(args).ok()?, move |_, input| {
            let id = input.get("skillId")?.clone();
            let fields = kind
                .metadata(id, Value::from, |separator| resource_path(input, separator))
                .ok()?;
            Some(
                fields
                    .into_iter()
                    .map(|(name, value)| (name.to_owned(), value))
                    .collect(),
            )
        }))
    }

    fn prepare(&self, args: Value, context: ToolContext) -> Result<PreparedTool, Error> {
        let args = serde_json::from_value(self.parse(&args)?).map_err(invalid)?;
        let mut tool = self.clone();
        tool.tools.catalog = tool.tools.catalog.with_cancel(context.cancel.clone());
        Ok(PreparedTool {
            mode: ToolMode::Exclusive,
            body: Box::pin(async move {
                if let Some(reason) = context.cancel.reason() {
                    return Err(Error::Cancelled { reason: reason.into() });
                }
                tool.execute(args).await.map_err(|error| Error::Tool {
                    code: "TOOL_FAILED".into(),
                    message: error.0,
                })
            }),
        })
    }
}
