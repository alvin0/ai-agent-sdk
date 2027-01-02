//! Resolve code-only visibility against one checked catalog snapshot.
use crate::agent_mode::control_names::is_top_level_control;
use crate::tool::grant::access::{
    self,
    expand::{self, Catalog, Expansion, Target},
};
use serde::Deserialize;
use std::convert::Infallible;
use std::{
    collections::{HashMap, HashSet},
    fmt,
};

/// A default source omits SDK-generated controls. An explicit selector may
/// match one, subject to the separate prohibition on top-level controls.
#[derive(Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Selector {
    Tool { name: String },
    Source { id: String, explicit: bool },
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Grant {
    pub(super) tool: String,
    pub(super) code_only: bool,
    pub(super) max_calls: u16,
    pub(super) allow: Vec<Selector>,
    pub(super) constraints: Vec<Vec<Selector>>,
    pub(super) inherited_hidden: Option<Vec<Selector>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct ToolFacts {
    pub(super) name: String,
    pub(super) source: Option<String>,
    pub(super) generated: bool,
    #[serde(default)]
    pub(super) generation: u32,
    #[serde(default)]
    pub(super) context: bool,
    #[serde(default)]
    pub(super) description: String,
    #[serde(default)]
    pub(super) parameters: std::sync::Arc<serde_json::Value>,
    pub(super) output_schema: Option<std::sync::Arc<serde_json::Value>>,
}

#[derive(Default)]
struct Scope {
    names: HashSet<String>,
    explicit_sources: HashSet<String>,
    default_sources: HashSet<String>,
}

impl Scope {
    fn compile(selectors: Vec<Selector>) -> Self {
        let mut scope = Self::default();
        for selector in selectors {
            match selector {
                Selector::Tool { name } => scope.names.insert(name),
                Selector::Source { id, explicit: true } => scope.explicit_sources.insert(id),
                Selector::Source { id, explicit: false } => scope.default_sources.insert(id),
            };
        }
        scope
    }

    fn matches(&self, name: &str, facts: Option<&ToolFacts>) -> bool {
        self.contains(
            name,
            facts.and_then(|tool| tool.source.as_deref()),
            facts.is_some_and(|tool| tool.generated),
        )
    }

    fn source(&self, id: &str) -> Option<bool> {
        if self.explicit_sources.contains(id) {
            Some(true)
        } else {
            self.default_sources.contains(id).then_some(false)
        }
    }

    fn hidden(inherited: Option<Vec<Selector>>, allow: &[Selector], constraints: &[Vec<Selector>]) -> Vec<Self> {
        expand::hidden(inherited.map(|entries| vec![Self::compile(entries)]), || {
            std::iter::once(allow.to_vec())
                .chain(constraints.iter().cloned())
                .map(Self::compile)
                .collect()
        })
    }

    fn contains(&self, name: &str, source: Option<&str>, generated: bool) -> bool {
        let Ok(included) = expand::contains(
            self.names.contains(name),
            || Ok::<_, Infallible>(source.and_then(|id| self.source(id))),
            || Ok(generated),
        );
        included
    }
}

pub(super) struct Exposure {
    programs: HashMap<String, Program>,
    hidden: Vec<Vec<Scope>>,
}

struct Program {
    // Position among immutable program grants. A change in the model's
    // tool list can never give another program ownership of a handle.
    owner: crate::run_engine::ToolId,
    max_calls: u16,
    selection: Vec<Selector>,
    restrictions: Vec<Scope>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum ConfigFault {
    InvalidLimit(String),
    Duplicate(String),
    Native(String),
}

pub(super) struct Granted<'a> {
    pub(super) owner: crate::run_engine::ToolId,
    pub(super) max_calls: u16,
    pub(super) tools: Vec<(&'a str, Option<&'a ToolFacts>)>,
}

#[derive(Debug, Eq, PartialEq)]
pub(in crate::run_engine) struct HiddenChoice(String);

impl fmt::Display for HiddenChoice {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (prefix, suffix) = access::HIDDEN;
        write!(output, "{prefix}{}{suffix}", self.0)
    }
}

struct Pinned<'a> {
    tools: &'a [ToolFacts],
    index: HashMap<&'a str, &'a ToolFacts>,
}

impl<'a> Catalog for Pinned<'a> {
    type Name = &'a str;
    type Tool = &'a ToolFacts;
    type Source = &'a str;
    type Error = Infallible;
    fn lookup(&self, name: &Self::Name) -> Result<Option<Self::Tool>, Infallible> {
        Ok(self.index.get(name).copied())
    }
    fn name(&self, entry: &Self::Tool) -> Result<Self::Name, Infallible> {
        Ok(entry.name.as_str())
    }
    fn source(&self, entry: &Self::Tool) -> Result<Option<Self::Source>, Infallible> {
        Ok(entry.source.as_deref())
    }
    fn each(&self, visit: impl FnMut(Self::Tool) -> Result<(), Infallible>) -> Result<(), Infallible> {
        self.tools.iter().try_for_each(visit)
    }
}

impl Exposure {
    pub(super) fn compile(grants: Vec<Grant>, native: &[String]) -> Result<Self, ConfigFault> {
        let mut exposure = Self {
            programs: HashMap::with_capacity(grants.len()),
            hidden: Vec::new(),
        };
        let native = native.iter().map(String::as_str).collect::<HashSet<_>>();
        for Grant {
            tool,
            code_only,
            max_calls,
            allow,
            constraints,
            inherited_hidden,
        } in grants
        {
            if access::call_cap(Some(f64::from(max_calls))).is_err() {
                return Err(ConfigFault::InvalidLimit(tool));
            }
            if let Some(name) = allow.iter().find_map(|selector| match selector {
                Selector::Tool { name } if native.contains(name.as_str()) => Some(name),
                _ => None,
            }) {
                return Err(ConfigFault::Native(name.clone()));
            }
            if code_only {
                exposure
                    .hidden
                    .push(Scope::hidden(inherited_hidden, &allow, &constraints));
            }
            let constraints = constraints.into_iter().map(Scope::compile).collect();
            let position =
                u32::try_from(exposure.programs.len()).map_err(|_| ConfigFault::InvalidLimit(tool.clone()))?;
            if exposure
                .programs
                .insert(
                    tool.clone(),
                    Program {
                        owner: crate::run_engine::ToolId(position),
                        max_calls,
                        selection: allow,
                        restrictions: constraints,
                    },
                )
                .is_some()
            {
                return Err(ConfigFault::Duplicate(tool));
            }
        }
        Ok(exposure)
    }

    pub(super) fn registered(&self, name: &str) -> bool {
        self.programs.contains_key(name)
    }

    pub(super) fn grants<'a>(&'a self, name: &str, catalog: &'a [ToolFacts]) -> Option<Granted<'a>> {
        let program = self.programs.get(name)?;
        let mut seen = HashSet::new();
        let mut tools = Vec::new();
        let mut admit = |selector: &Selector, name: &'a str, entry: Option<&'a ToolFacts>| {
            if let (Selector::Source { explicit, .. }, Some(fact)) = (selector, entry)
                && !access::source_selects(*explicit, fact.generated)
            {
                return;
            }
            if self.can_call(name)
                && matches!(
                    access::permitted(
                        program
                            .restrictions
                            .iter()
                            .map(|scope| { Ok::<_, std::convert::Infallible>(scope.matches(name, entry)) })
                    ),
                    Ok(true)
                )
                && seen.insert(name)
            {
                tools.push((name, entry));
            }
        };
        let index = catalog.iter().map(|entry| (entry.name.as_str(), entry)).collect();
        let mut selection = Expansion::new(Pinned { tools: catalog, index });
        for selector in &program.selection {
            let target = match selector {
                Selector::Tool { name } => Target::Tool(name.as_str()),
                Selector::Source { id, .. } => Target::Source(|| Ok(id.as_str())),
            };
            let Ok(()) = selection.expand(target, |name, tool| {
                admit(selector, name, tool);
                Ok(())
            });
        }
        Some(Granted {
            owner: program.owner,
            max_calls: program.max_calls,
            tools,
        })
    }

    pub(super) fn visible(&self, catalog: &[ToolFacts], choice: Option<&str>) -> Result<Vec<usize>, HiddenChoice> {
        if let Some(name) = choice {
            let facts = catalog.iter().find(|tool| tool.name == name);
            Self::check_choice(name, self.hidden(name, facts))?;
        }
        Ok(catalog
            .iter()
            .enumerate()
            .filter_map(|(index, tool)| (!self.hidden(&tool.name, Some(tool))).then_some(index))
            .collect())
    }

    pub(super) fn check_choice(name: &str, hidden: bool) -> Result<(), HiddenChoice> {
        access::check_choice(hidden).map_err(|_| HiddenChoice(name.into()))
    }

    pub(super) fn hidden(&self, name: &str, facts: Option<&ToolFacts>) -> bool {
        self.hidden_at(
            name,
            facts.and_then(|t| t.source.as_deref()),
            facts.is_some_and(|t| t.generated),
        )
    }

    pub(super) fn hidden_at(&self, name: &str, source: Option<&str>, generated: bool) -> bool {
        self.can_call(name)
            && self
                .hidden
                .iter()
                .any(|grant| grant.iter().all(|scope| scope.contains(name, source, generated)))
    }

    fn can_call(&self, name: &str) -> bool {
        access::callable(self.programs.contains_key(name), is_top_level_control(name))
    }
}

pub(super) fn narrow(children: &mut Vec<Selector>, tools: &crate::run_engine::ToolCatalog) {
    crate::team::worker_launch::role_children(
        children,
        |child| match child {
            Selector::Tool { name } => Some(name.as_str()),
            Selector::Source { .. } => None,
        },
        |name| tools.contains_key(name),
    );
}

#[cfg(test)]
mod tests {
    use super::{Exposure, Grant, Selector, ToolFacts};

    fn tool(name: &str, source: Option<&str>, generated: bool) -> ToolFacts {
        ToolFacts {
            name: name.into(),
            source: source.map(String::from),
            generated,
            generation: 0,
            context: false,
            description: String::new(),
            parameters: serde_json::Value::Null.into(),
            output_schema: None,
        }
    }

    #[test]
    fn filters_new_sources_in_catalog_order_and_rejects_only_a_hidden_forced_choice() -> Result<(), super::ConfigFault>
    {
        let grant = Grant {
            tool: "program".into(),
            code_only: true,
            max_calls: 3,
            allow: vec![Selector::Source {
                id: "workspace".into(),
                explicit: false,
            }],
            constraints: vec![vec![
                Selector::Tool { name: "pick".into() },
                Selector::Tool {
                    name: "generated".into(),
                },
            ]],
            inherited_hidden: None,
        };
        let exposure = Exposure::compile(vec![grant], &[])?;
        let mut catalog = [
            tool("pick", None, false),
            tool("generated", Some("workspace"), true),
            tool("outside-grant", Some("workspace"), false),
            tool("program", Some("workspace"), false),
        ];
        assert_eq!(exposure.visible(&catalog, Some("pick")), Ok(vec![0, 1, 2, 3]));
        let [pick, ..] = &mut catalog;
        pick.source = Some("workspace".into());
        assert_eq!(exposure.visible(&catalog, None), Ok(vec![1, 2, 3]));
        assert_eq!(
            exposure
                .visible(&catalog, Some("pick"))
                .map_err(|cause| cause.to_string()),
            Err("toolChoice names pick, hidden by code-only exposure".into()),
        );
        Ok(())
    }
}
