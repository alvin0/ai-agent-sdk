//! Tool descriptors retained by the team and projected for the current member.
pub(crate) mod compatibility;
mod forum;
mod recent;
mod tool;
use super::surface_model::{batch::batch_metadata, result_page, tools};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub(crate) use tool::Tool;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Schema {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) parameters: Value,
}

impl Schema {
    pub(crate) fn from_metadata(metadata: Value) -> Result<Self, serde_json::Error> {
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

pub(crate) struct Disclosure {
    pub(crate) eager: bool,
    pub(crate) instructions: Surface,
}

pub(crate) fn disclosure(legacy: bool, disabled: bool) -> Disclosure {
    Disclosure {
        eager: legacy || disabled,
        instructions: if legacy { Surface::Legacy } else { Surface::Lean },
    }
}

/// How to present team controls and instructions to a model.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    /// A compact set of controls. This is the default.
    #[default]
    Lean,
    /// Use legacy team instructions and tool names.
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
    /// The application makes the workers.
    pub(crate) makes_workers: bool,
}

#[derive(Clone)]
pub(crate) struct Catalog {
    progressive: bool,
    makes_workers: bool,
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

/// The controls that a member can call now.
#[derive(Clone, Copy, Default)]
pub(crate) struct Offer {
    tools: Offered,
    /// A task hook wave is owned by the coordinator rather than an application tool handle.
    pub(crate) task_queue: bool,
    /// A host-backed spawn runs inside the tool body deadline, including factory setup.
    pub(crate) spawn_timeout_ms: Option<u32>,
    pub(crate) worker_timeout_ms: Option<u32>,
    pub(crate) wait_timeout_ms: Option<u32>,
    makes_workers: bool,
}

/// A lead has fewer controls before its team has a worker.
#[derive(Clone, Copy, Default)]
enum Offered {
    #[default]
    All,
    NoProgress,
    Initial,
}

impl Offer {
    /// Live controls time the entire operation. A joined batch can spend both limits.
    pub(crate) fn body_timeout(self, tool: Tool) -> Option<f64> {
        match tool {
            Tool::Spawn => self.spawn_timeout_ms.map(f64::from),
            Tool::SpawnBatch => Some(super::surface_model::batch::timeout_ms(
                f64::from(self.spawn_timeout_ms?),
                f64::from(self.wait_timeout_ms?),
            )),
            Tool::Close => self.worker_timeout_ms.map(f64::from),
            Tool::Wait => {
                Some((f64::from(self.wait_timeout_ms?) + 1_000.0).min(f64::from(crate::leaf::constants::MAX_TIMER_MS)))
            }
            _ => None,
        }
    }

    pub(crate) fn has(self, tool: Tool) -> bool {
        match self.tools {
            Offered::All => true,
            Offered::NoProgress => tool != Tool::Progress,
            Offered::Initial => tool.initial(),
        }
    }

    /// The call can stand still until other members, or a factory of the application, have done
    /// their work.
    pub(crate) fn waits(self, tool: Tool) -> bool {
        tool.waits() || self.makes_workers && tool == Tool::Spawn
    }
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
            makes_workers: options.makes_workers,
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

    pub(crate) fn eager(&self) -> bool {
        !self.progressive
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

    /// The tools of a collaborating team. A pair of members has a limited number of messages that start a run.
    pub(crate) fn collaborate(&mut self, pair_limit: u64) -> Result<(), serde_json::Error> {
        self.progressive = false;
        let progress = self
            .lead
            .last()
            .is_some_and(|(kind, _)| *kind == Tool::Progress)
            .then(|| self.lead.pop())
            .flatten();
        Self::add_board(&mut self.lead, (true, pair_limit))?;
        self.lead.extend(progress);
        for entries in [
            &mut self.public_reporting,
            &mut self.public_full,
            &mut self.reporting_worker,
            &mut self.full_worker,
        ] {
            Self::add_board(entries, (false, pair_limit))?;
        }
        Ok(())
    }

    fn add_board(entries: &mut Vec<(Tool, Schema)>, (lead, pair_limit): (bool, u64)) -> Result<(), serde_json::Error> {
        entries.retain(|(kind, _)| *kind != Tool::Followup);
        for (_, schema) in entries.iter_mut().filter(|(kind, _)| *kind == Tool::Message) {
            *schema = Schema::from_metadata(compatibility::shared_message(pair_limit))?;
        }
        if let Value::Array(schemas) = super::board_tools::schemas(lead) {
            for (kind, row) in super::board_tools::TASK_TOOLS.into_iter().zip(schemas) {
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
        self.catalog(access)
            .iter()
            .filter_map(move |(tool, schema)| self.offer(access).has(*tool).then_some((*tool, schema)))
    }

    pub(crate) const fn offer(&self, access: Access) -> Offer {
        let tools = match access {
            Access::Lead { disclosed: false } if self.progressive => Offered::Initial,
            Access::Lead { disclosed: false } => Offered::NoProgress,
            _ => Offered::All,
        };
        Offer {
            tools,
            task_queue: false,
            spawn_timeout_ms: None,
            worker_timeout_ms: None,
            wait_timeout_ms: None,
            makes_workers: self.makes_workers,
        }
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
