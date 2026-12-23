//! Tool descriptors retained by the team and projected for the current member.
mod compatibility;
mod forum;
mod recent;
use super::surface_model::{batch::batch_metadata, result_page, tools};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Tool {
    Spawn,
    SpawnBatch,
    Close,
    Send,
    List,
    Message,
    Followup,
    Wait,
    Result,
    Progress,
    DependencyResult,
    BoardChannels,
    BoardPost,
    BoardAppend,
    BoardSubscribe,
    BoardList,
    BoardRead,
    MemoryRead,
    MemoryNote,
    TaskCreate,
    TaskList,
    TaskUpdate,
}

impl Tool {
    pub(crate) const fn budget_exempt(self) -> bool {
        matches!(
            self,
            Self::TaskCreate
                | Self::TaskList
                | Self::TaskUpdate
                | Self::Close
                | Self::Send
                | Self::List
                | Self::Message
                | Self::Followup
                | Self::Wait
                | Self::Result
        )
    }

    pub(crate) const fn concurrent(self) -> bool {
        matches!(
            self,
            Self::Spawn | Self::SpawnBatch | Self::List | Self::Result | Self::DependencyResult
        )
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::BoardChannels => "list_channels",
            Self::BoardPost => "post",
            Self::BoardAppend => "append",
            Self::BoardSubscribe => "subscribe",
            Self::BoardList => "list_posts",
            Self::BoardRead => "read_post",
            Self::MemoryRead => "memory_read",
            Self::MemoryNote => "memory_note",
            Self::TaskCreate => "task_create",
            Self::TaskList => "task_list",
            Self::TaskUpdate => "task_update",
            Self::Spawn => "spawn_agent",
            Self::SpawnBatch => "spawn_agents",
            Self::Close => "close_agent",
            Self::Send => "send_input",
            Self::List => "list_agents",
            Self::Message => "send_message",
            Self::Followup => "followup_task",
            Self::Wait => "wait_agents",
            Self::Result => "get_agent_result",
            Self::Progress => "progress_updates",
            Self::DependencyResult => "read_dependency_result",
        }
    }
}

impl Tool {
    pub(crate) const fn is_memory(self) -> bool {
        matches!(self, Self::MemoryNote | Self::MemoryRead)
    }
    pub(crate) const fn initial(self) -> bool {
        self.is_board()
            || matches!(
                self,
                Self::Spawn | Self::SpawnBatch | Self::MemoryNote | Self::MemoryRead
            )
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Schema {
    name: String,
    description: String,
    parameters: Value,
}

impl Schema {
    fn from_metadata(metadata: Value) -> Result<Self, serde_json::Error> {
        #[derive(serde::Deserialize)]
        struct Shape {
            name: String,
            description: String,
            parameters: Value,
        }
        let Shape {
            name,
            description,
            parameters,
        } = serde_json::from_value(metadata)?;
        Ok(Self {
            name,
            description,
            parameters,
        })
    }
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Surface {
    #[default]
    Lean,
    Legacy,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct WaitLimits {
    pub(crate) minimum: u32,
    pub(crate) timeout: Option<u32>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Options {
    pub(crate) eager: bool,
    pub(crate) surface: Surface,
    pub(crate) wait_limits: WaitLimits,
    pub(crate) protected: bool,
    pub(crate) allow_spawn: bool,
    pub(crate) allow_batch: bool,
    pub(crate) progress: bool,
    pub(crate) max_batch_items: u16,
}

#[derive(Clone)]
pub(crate) struct Catalog {
    progressive: bool,
    surface: Surface,
    lead: Vec<(Tool, Schema)>,
    public_reporting: Vec<(Tool, Schema)>,
    public_full: Vec<(Tool, Schema)>,
    reporting_worker: Vec<(Tool, Schema)>,
    full_worker: Vec<(Tool, Schema)>,
    dependency_result: Schema,
}

#[derive(Clone, Copy)]
pub(crate) enum Access {
    Lead { disclosed: bool },
    Reporting,
    Full,
    Disabled,
}

impl Catalog {
    fn new(options: Options, roles: &Value) -> Result<Self, serde_json::Error> {
        let compatibility = matches!(options.surface, Surface::Legacy);
        let progressive = !options.eager && !compatibility && (options.allow_spawn || options.allow_batch);
        let mut lead = Vec::new();
        if options.allow_spawn {
            let descriptor = match options.surface {
                Surface::Lean => tools::spawn_metadata(options.eager, roles.clone()),
                Surface::Legacy => compatibility::spawn(roles.clone()),
            };
            lead.push((Tool::Spawn, descriptor));
        }
        if options.allow_batch {
            lead.push((
                Tool::SpawnBatch,
                batch_metadata(f64::from(options.max_batch_items), roles.clone(), None),
            ));
        }
        lead.push((
            Tool::Close,
            match options.surface {
                Surface::Lean => tools::close(options.protected),
                Surface::Legacy => compatibility::close(options.protected),
            },
        ));
        let public_full = compatibility::worker(options.wait_limits, true);
        let full_worker = worker_metadata(options, true);
        let lead_controls = match options.surface {
            Surface::Lean => &full_worker,
            Surface::Legacy => &public_full,
        };
        lead.extend(lead_controls.iter().cloned());
        if options.progress {
            lead.push((Tool::Progress, tools::progress()));
        }
        Ok(Self {
            progressive,
            surface: options.surface,
            public_reporting: schema(compatibility::worker(options.wait_limits, false))?,
            public_full: schema(public_full)?,
            lead: schema(lead)?,
            reporting_worker: schema(worker_metadata(options, false))?,
            full_worker: schema(full_worker)?,
            dependency_result: Schema {
                name: Tool::DependencyResult.name().into(),
                description: concat!(
                    "Read a bounded page from an original dependency result, including after closure. ",
                    "Full handoffs already contain the same result. Use nextOffset until null; ",
                    "partial/failed results are not completed work.",
                )
                .into(),
                parameters: serde_json::json!({
                    "type":"object","properties":{"name":{"type":"string"},"offset":{"type":"integer","minimum":0}},
                    "required":["name"],"additionalProperties":false,
                }),
            },
        })
    }

    pub(crate) fn enable_memory(&mut self) {
        use serde_json::json;
        for (tool, schema) in &mut self.lead {
            let fields = match tool {
                Tool::Spawn => schema.parameters.pointer_mut("/properties"),
                Tool::SpawnBatch => schema.parameters.pointer_mut("/properties/tasks/items/properties"),
                _ => None,
            };
            if let Some(fields) = fields {
                fields["fork"] = json!({
                    "type":"string","enum":["all","none","memory"],
                    "description":"Use instead of context. memory gives the brief and team memory without lead history."
                });
            }
        }
        let kind = json!({"type":"string","enum":["objective","constraint","decision","fact","progress","next-step"]});
        for entries in [
            &mut self.lead,
            &mut self.reporting_worker,
            &mut self.full_worker,
            &mut self.public_reporting,
            &mut self.public_full,
        ] {
            entries.push((
                Tool::MemoryNote,
                Schema {
                    name: "memory_note".into(),
                    description: "Share a team note. Supply an id to pin or update a record. Never store secrets."
                        .into(),
                    parameters: json!({
                        "type":"object","properties":{"kind":kind,"text":{"type":"string"},
                        "id":{"type":"string","maxLength":128}},
                        "required":["kind","text"],"additionalProperties":false
                    }),
                },
            ));
            entries.push((
                Tool::MemoryRead,
                Schema {
                    name: "memory_read".into(),
                    description: "Search team records by text, id or kind. Returns bounded results with authors."
                        .into(),
                    parameters: json!({
                        "type":"object","properties":{"kinds":{"type":"array","items":kind,"maxItems":6},
                        "query":{"type":"string","maxLength":512},"limit":{"type":"integer","minimum":1,"maximum":50}},
                        "additionalProperties":false
                    }),
                },
            ));
        }
    }
    pub(crate) fn collaborate(&mut self) -> Result<(), serde_json::Error> {
        self.progressive = false;
        let progress = self
            .lead
            .last()
            .is_some_and(|(kind, _)| *kind == Tool::Progress)
            .then(|| self.lead.pop())
            .flatten();
        Self::add_board(&mut self.lead, true)?;
        self.lead.extend(progress);
        for entries in [
            &mut self.public_reporting,
            &mut self.public_full,
            &mut self.reporting_worker,
            &mut self.full_worker,
        ] {
            Self::add_board(entries, false)?;
        }
        Ok(())
    }

    fn add_board(entries: &mut Vec<(Tool, Schema)>, lead: bool) -> Result<(), serde_json::Error> {
        entries.retain(|(kind, _)| *kind != Tool::Followup);
        if let Value::Array(schemas) = super::board_tools::schemas(lead) {
            for (kind, row) in [Tool::TaskCreate, Tool::TaskList, Tool::TaskUpdate]
                .into_iter()
                .zip(schemas)
            {
                entries.push((kind, Schema::from_metadata(row)?));
            }
        }
        Ok(())
    }

    pub(crate) fn to_model(&self, access: Access, dependencies: bool, memory: bool) -> impl Iterator<Item = &Schema> {
        dependencies.then_some(&self.dependency_result).into_iter().chain(
            self.visible(access)
                .filter(move |(tool, _)| memory || !tool.is_memory())
                .map(|(_, schema)| schema),
        )
    }

    pub(crate) fn visible(&self, access: Access) -> impl Iterator<Item = (Tool, &Schema)> {
        self.catalog(access).iter().filter_map(move |(tool, schema)| {
            let visible = match access {
                Access::Lead { disclosed: false } => *tool != Tool::Progress && (!self.progressive || tool.initial()),
                _ => true,
            };
            visible.then_some((*tool, schema))
        })
    }

    pub(crate) fn public(&self, full: bool) -> impl Iterator<Item = (Tool, &Schema)> {
        let entries = if full {
            &self.public_full
        } else {
            &self.public_reporting
        };
        entries.iter().map(|(tool, schema)| (*tool, schema))
    }

    pub(crate) fn registered(&self, access: Access) -> impl Iterator<Item = Tool> {
        self.catalog(access).iter().map(|(tool, _)| *tool)
    }

    fn catalog(&self, access: Access) -> &[(Tool, Schema)] {
        match access {
            Access::Lead { .. } => &self.lead,
            Access::Reporting => match self.surface {
                Surface::Lean => &self.reporting_worker,
                Surface::Legacy => &self.public_reporting,
            },
            Access::Full => match self.surface {
                Surface::Lean => &self.full_worker,
                Surface::Legacy => &self.public_full,
            },
            Access::Disabled => &[],
        }
    }
}

fn worker_metadata(options: Options, full: bool) -> Vec<(Tool, Value)> {
    let mut entries = vec![(Tool::Send, tools::send(options.eager, options.protected, full))];
    if full {
        entries.extend([
            (Tool::Wait, tools::wait(options.eager)),
            (
                Tool::Result,
                result_page::metadata((!options.eager).then_some(tools::COMPACT_RESULT_DESCRIPTION)),
            ),
        ]);
    }
    entries
}

fn schema(entries: Vec<(Tool, Value)>) -> Result<Vec<(Tool, Schema)>, serde_json::Error> {
    entries
        .into_iter()
        .map(|(tool, metadata)| Schema::from_metadata(metadata).map(|schema| (tool, schema)))
        .collect()
}
