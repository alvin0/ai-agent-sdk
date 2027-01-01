//! Retain a checked capability generation and project model visibility from it.
use super::exposure::{Exposure, Grant, Granted, HiddenChoice, ToolFacts};
use crate::run_engine::{
    AgentRun, EffectId, Fault, ModelStage, ToolCatalog, deep::Mode, model_catalog::CatalogRef,
    protocol::ToolRegistration,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Config {
    #[serde(default)]
    restricted: bool,
    #[serde(skip)]
    fixed: Option<Arc<[ToolFacts]>>,
    #[serde(skip)]
    dispatch: Option<ToolCatalog>,
    #[serde(skip)]
    pub(super) sections: Option<Arc<[super::context::Section]>>,
    grants: Vec<Grant>,
    native: Vec<String>,
    forced: Option<String>,
}

impl Config {
    pub(in crate::run_engine) fn admission_limit(&self, name: &str) -> Option<f64> {
        let grant = self.grants.iter().find(|grant| grant.tool == name)?;
        Some(crate::tool::grant::access::admission_limit(f64::from(grant.max_calls)))
    }

    pub(super) fn fixed(
        grants: Vec<Grant>,
        native: Vec<String>,
        tools: Arc<[ToolFacts]>,
        sections: Arc<[super::context::Section]>,
    ) -> Self {
        Self {
            grants,
            native,
            fixed: Some(tools),
            dispatch: None,
            sections: Some(sections),
            restricted: false,
            forced: None,
        }
    }

    pub(in crate::run_engine) fn for_session(mut self, tools: &ToolCatalog) -> Self {
        if self.fixed.is_some() {
            self.dispatch = Some(tools.clone());
        }
        if self.restricted {
            self.grants.retain(|grant| tools.contains_key(&grant.tool));
        }
        self
    }
}

pub(super) struct Catalog {
    exposure: Exposure,
    forced: Option<String>,
    version: Option<EffectId>,
    capabilities: Arc<[ToolFacts]>,
    full: Option<ToolCatalog>,
    program_names: Vec<String>,
}

pub(in crate::run_engine) enum AdmissionFault {
    Invalid(Fault),
    Hidden(HiddenChoice),
}

pub(in crate::run_engine) struct Visible {
    pub(in crate::run_engine) slots: Vec<u32>,
    pub(in crate::run_engine) dispatch: ToolCatalog,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Descriptor {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) parameters: Arc<Value>,
    pub(super) output: SchemaKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) output_schema: Option<Arc<Value>>,
}

/// A child tool declaration, independent of the outcome of any particular call.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SchemaKind {
    /// A supported result schema. Every value must match it.
    Declared,
    /// A declared schema outside the supported subset. Values remain unchecked.
    Unsupported,
    /// No declared schema. The default for application tools.
    Unknown,
}

pub(super) struct Scope {
    pub(super) owner: crate::run_engine::ToolId,
    pub(super) descriptors: Vec<Descriptor>,
    pub(super) maximum: u16,
    pub(super) children: BTreeMap<String, super::work::GrantedTool>,
}

impl Catalog {
    pub(super) fn new(config: Config) -> Result<Self, Fault> {
        let program_names = config.grants.iter().map(|grant| grant.tool.clone()).collect();
        let exposure = Exposure::compile(config.grants, &config.native).map_err(|_| Fault::InvalidConfig)?;
        Ok(Self {
            exposure,
            forced: config.forced,
            version: None,
            capabilities: config.fixed.unwrap_or_default(),
            full: config.dispatch,
            program_names,
        })
    }

    // The last admitted model capture ordinal is local to this run. A
    // reference pins the immutable definitions and their registration slots.
    pub(super) fn resolve(&self, reference: CatalogRef) -> Result<Arc<[ToolFacts]>, Fault> {
        if self.version != Some(reference.version)
            || !self
                .capabilities
                .iter()
                .map(|tool| tool.generation)
                .eq(reference.generations)
        {
            return Err(Fault::CompletionKind);
        }
        Ok(Arc::clone(&self.capabilities))
    }

    pub(super) fn admit(
        &mut self,
        (version, registrations, capabilities): (EffectId, Vec<ToolRegistration>, Arc<[ToolFacts]>),
        stage: Option<ModelStage>,
        (mode, clarification): (Mode, bool),
    ) -> Result<Visible, AdmissionFault> {
        // Only resolve() can supply the same Arc across wire calls. Recompute
        // visibility even on hits since the model stage can change.
        let full = if Arc::ptr_eq(&capabilities, &self.capabilities) && self.version.is_some() {
            if !registrations.is_empty() {
                return Err(AdmissionFault::Invalid(Fault::CompletionKind));
            }
            self.full
                .clone()
                .ok_or(AdmissionFault::Invalid(Fault::CompletionKind))?
        } else {
            let full = AgentRun::catalog(registrations, (mode, clarification)).map_err(AdmissionFault::Invalid)?;
            verify_slots(&full, &capabilities).map_err(AdmissionFault::Invalid)?;
            full
        };
        // A refresh between sibling calls changes dispatch. Only a new
        // request must validate a forced model choice against the new tools.
        let forced = match stage {
            Some(ModelStage::Standard | ModelStage::Process) => self.forced.as_deref(),
            Some(ModelStage::Final | ModelStage::ForcedFinal) | None => None,
        };
        let positions = self
            .exposure
            .visible(&capabilities, forced)
            .map_err(AdmissionFault::Hidden)?;
        let slots: Vec<u32> = positions
            .iter()
            .copied()
            .map(u32::try_from)
            .collect::<Result<_, _>>()
            .map_err(|_| AdmissionFault::Invalid(Fault::InvalidConfig))?;
        let dispatch = if positions.len() == capabilities.len() {
            Arc::clone(&full)
        } else {
            let mut filtered = std::collections::HashMap::with_capacity(slots.len() + 2);
            for position in positions {
                let name = &capabilities
                    .get(position)
                    .ok_or(AdmissionFault::Invalid(Fault::InvalidConfig))?
                    .name;
                let tool = full.get(name).ok_or(AdmissionFault::Invalid(Fault::InvalidConfig))?;
                filtered.insert(name.clone(), *tool);
            }
            for (name, tool) in full.iter().filter(|(name, registration)| {
                registration.local && !capabilities.iter().any(|tool| tool.name == **name)
            }) {
                filtered.insert(name.clone(), *tool);
            }
            Arc::new(filtered)
        };
        self.version = Some(version);
        self.capabilities = capabilities;
        self.full = Some(full);
        Ok(Visible { slots, dispatch })
    }

    pub(super) fn context_names(&self) -> &[String] {
        &self.program_names
    }

    pub(super) fn contexts(&self, capabilities: &[ToolFacts]) -> Vec<super::context::Request> {
        self.program_names
            .iter()
            .map(|name| {
                let render = capabilities.iter().any(|tool| tool.name == *name && tool.context);
                let source = if render {
                    self.exposure
                        .grants(name, capabilities)
                        .map_or(super::context::Input::Absent, context_input)
                } else {
                    super::context::Input::Absent
                };
                super::context::Request {
                    name: name.clone(),
                    source,
                }
            })
            .collect()
    }

    pub(super) fn filter_fixed(&self, tools: &mut ToolCatalog) {
        if self.full.is_none() {
            return;
        }
        for tool in self.capabilities.iter() {
            if self.exposure.hidden(&tool.name, Some(tool)) {
                Arc::make_mut(tools).remove(&tool.name);
            }
        }
    }

    pub(super) fn registered(&self, name: &str) -> bool {
        self.exposure.registered(name)
    }

    pub(super) fn program(
        &self,
        (name, defaults): (&str, &super::child::Config),
        pipeline: Option<crate::run_engine::tool_deadline::PipelineDeadline>,
    ) -> Option<Result<Scope, usize>> {
        let full = self.full.as_ref()?;
        let grant = self.exposure.grants(name, &self.capabilities)?;
        let resolved = grant.tools.iter().filter(|(_, tool)| tool.is_some()).count();
        if resolved > usize::from(crate::tool::grant::access::CHILDREN) {
            return Some(Err(resolved));
        }
        let mut descriptors = Vec::with_capacity(grant.tools.len());
        let mut children = BTreeMap::new();
        for (name, metadata) in grant.tools {
            let registration = full.get(name);
            let output_schema = metadata.and_then(|tool| tool.output_schema.as_ref());
            let compiled =
                output_schema.and_then(|schema| crate::tool_output::schema_tree::captured::Schema::capture(schema));
            if let Some(facts) = metadata {
                let output = match (output_schema.is_some(), compiled.is_some()) {
                    (_, true) => SchemaKind::Declared,
                    (true, false) => SchemaKind::Unsupported,
                    (false, false) => SchemaKind::Unknown,
                };
                descriptors.push(Descriptor {
                    name: name.into(),
                    description: facts.description.clone(),
                    parameters: facts.parameters.clone(),
                    output,
                    output_schema: compiled.as_ref().and(output_schema).cloned(),
                });
            }
            let definition = registration
                .zip(metadata)
                .map(|(entry, tool)| super::retained::Definition {
                    tool: entry.id,
                    generation: tool.generation,
                });
            children.insert(
                name.into(),
                super::work::GrantedTool {
                    definition,
                    budget_exempt: registration.is_some_and(|entry| entry.budget_exempt),
                    config: super::child::Config {
                        awaits_person: registration.is_some_and(|entry| entry.awaits_person),
                        timeout: if registration.is_some_and(|entry| entry.local) {
                            None
                        } else {
                            crate::run_engine::tool_deadline::ToolDeadline::earlier(
                                registration.and_then(|entry| entry.timeout),
                                registration.map_or(pipeline, |entry| entry.pipeline(pipeline)),
                            )
                        },
                        ..defaults.clone()
                    },
                    output_schema: compiled.map(Arc::new),
                },
            );
        }
        Some(Ok(Scope {
            owner: grant.owner,
            descriptors,
            maximum: grant.max_calls,
            children,
        }))
    }
}

pub(super) fn context_input(granted: Granted<'_>) -> super::context::Input {
    let tools = granted.tools.iter().filter_map(|(_, tool)| *tool).collect::<Vec<_>>();
    if tools.len() > usize::from(crate::tool::grant::access::CHILDREN) {
        super::context::Input::TooLarge { size: tools.len() }
    } else {
        super::context::Input::Render {
            tools: tools.into_iter().map(describe).collect(),
        }
    }
}

fn describe(facts: &ToolFacts) -> Descriptor {
    let compiled = facts
        .output_schema
        .as_deref()
        .and_then(crate::tool_output::schema_tree::captured::Schema::capture);
    Descriptor {
        name: facts.name.clone(),
        description: facts.description.clone(),
        parameters: facts.parameters.clone(),
        output: match (facts.output_schema.is_some(), compiled.is_some()) {
            (_, true) => SchemaKind::Declared,
            (true, false) => SchemaKind::Unsupported,
            (false, false) => SchemaKind::Unknown,
        },
        output_schema: compiled.and(facts.output_schema.as_ref()).cloned(),
    }
}

fn verify_slots(full: &ToolCatalog, facts: &[ToolFacts]) -> Result<(), Fault> {
    if facts.iter().enumerate().all(|(index, facts)| {
        full.get(&facts.name).is_some_and(|entry| {
            entry.id.0 as usize == index && (!entry.local || facts.name == crate::run_engine::deep::clarification::ASK)
        })
    }) {
        Ok(())
    } else {
        Err(Fault::InvalidConfig)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_successful_capture_can_supply_immutable_facts() -> Result<(), Box<dyn std::error::Error>> {
        let mut catalog =
            Catalog::new(serde_json::from_str(r#"{"grants":[],"native":[]}"#)?).map_err(|_| "invalid fixture")?;
        let rows: Arc<[ToolFacts]> = serde_json::from_str(
            r#"[
            {"name":"read","generation":0,"generated":false,"parameters":{"type":"object"}},
            {"name":"program","generation":1,"generated":false}
        ]"#,
        )?;
        let reference = |id, generations| CatalogRef {
            version: EffectId(id),
            generations,
        };
        let registrations = || {
            vec![
                ToolRegistration::Name("read".into()),
                ToolRegistration::Name("program".into()),
            ]
        };
        let admit = |catalog: &mut Catalog, id, tools, facts| {
            catalog.admit(
                (EffectId(id), tools, facts),
                Some(ModelStage::Standard),
                (Mode::Basic, false),
            )
        };
        assert!(catalog.resolve(reference(2, vec![0, 1])).is_err());
        assert!(admit(&mut catalog, 2, registrations(), rows.clone()).is_ok());
        for generations in [vec![], vec![0], vec![1, 0], vec![0, 1, 2], vec![2, 1]] {
            assert!(catalog.resolve(reference(2, generations)).is_err());
        }
        let pin = catalog.resolve(reference(2, vec![0, 1])).map_err(|_| "missing pin")?;
        assert!(Arc::ptr_eq(&pin, &rows));
        assert!(admit(&mut catalog, 3, registrations(), pin.clone()).is_err());
        assert!(catalog.resolve(reference(2, vec![0, 1])).is_ok());
        assert!(admit(&mut catalog, 4, vec![], pin.clone()).is_ok());
        assert!(catalog.resolve(reference(2, vec![0, 1])).is_err());
        assert!(catalog.resolve(reference(4, vec![0, 1])).is_ok());
        drop(catalog);
        assert_eq!(Arc::strong_count(&pin), 2);
        Ok(())
    }
}
