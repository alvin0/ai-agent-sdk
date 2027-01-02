//! A stage overrides exactly these parts of the base request.
use super::ModelStage;

pub(crate) struct Change {
    pub(crate) text: bool,
    pub(crate) disable_tools: bool,
    pub(crate) force: bool,
}

impl ModelStage {
    pub(crate) fn request_change(self, tools: bool) -> Change {
        let force = self == Self::ForcedFinal;
        Change {
            force,
            text: self == Self::Process,
            disable_tools: force || (self == Self::Final && tools),
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Template {
    name: ModelStage,
    label: &'static str,
    text: bool,
    disable: bool,
    when_tools: bool,
    forced: Option<String>,
}

/// The binding prepares the same projection for measuring and sending a request.
pub fn templates() -> impl serde::Serialize {
    use ModelStage::{Final, ForcedFinal, Process, Standard};
    [Standard, Process, Final, ForcedFinal].map(|stage| {
        let change = stage.request_change(false);
        Template {
            name: stage,
            label: match stage {
                Final => "finalAnswer",
                ForcedFinal => "forcedFinal",
                Standard | Process => stage.as_str(),
            },
            text: change.text,
            disable: change.disable_tools,
            when_tools: !change.disable_tools && stage.request_change(true).disable_tools,
            forced: change.force.then(|| crate::agent_loop::content::forced("")),
        }
    })
}

/// Location of the skill schemas inside the fixed part of a lead request.
pub struct LeadLayout {
    /// Number of fixed schemas following the skills.
    pub after: usize,
    /// Number of consecutive skill schemas.
    pub skills: usize,
    /// Whether the close control is already disclosed.
    pub eager: bool,
}

impl LeadLayout {
    /// Apply the same control positions and final provider slot to a native or host-supplied schema.
    pub fn project<T, E>(
        self,
        (fixed, controls): (Vec<T>, Vec<T>),
        provider: Option<&str>,
        mut name: impl FnMut(&T) -> Result<Option<String>, E>,
    ) -> Result<Vec<T>, E> {
        let mut projected = self.merge(fixed, controls, &mut name)?;
        crate::team::worker_launch::append_provider(&mut projected, provider, |tool, expected| {
            Ok(name(tool)?.as_deref() == Some(expected))
        })?;
        Ok(projected)
    }

    /// Keep the initial spawn controls before the skills, with other dynamic tools after them.
    pub fn merge<T, E>(
        self,
        mut fixed: Vec<T>,
        dynamic: Vec<T>,
        mut name: impl FnMut(&T) -> Result<Option<String>, E>,
    ) -> Result<Vec<T>, E> {
        let mut leading = 0;
        for tool in &dynamic {
            match name(tool)?.as_deref() {
                Some("spawn_agent" | "spawn_agents") => leading += 1,
                Some("close_agent") if self.eager || leading == 0 => leading += 1,
                _ => break,
            }
        }
        let tail = fixed.len().saturating_sub(self.after);
        let start = tail.saturating_sub(self.skills);
        let mut tools = dynamic.into_iter();
        let controls = tools.by_ref().take(leading).collect::<Vec<_>>();
        fixed.splice(tail..tail, tools);
        fixed.splice(start..start, controls);
        Ok(fixed)
    }
}

/// How a turn obtains tool registrations and accounts for program schemas.
pub struct CatalogPlan {
    /// Resolve the current catalog before building a request.
    pub capture: bool,
    /// Reuse the existing program widths when the pinned catalog is unchanged.
    pub measure_pinned: bool,
    /// Recheck the selected catalog when the next model step starts.
    pub refresh: bool,
}

impl CatalogPlan {
    /// Select the least work that preserves disclosure and source updates.
    pub fn new(programs: bool, pinned: bool, table: impl FnOnce() -> bool, source: impl FnOnce() -> bool) -> Self {
        let capture = programs || (!table() && source());
        Self {
            capture,
            measure_pinned: programs && pinned,
            refresh: capture || pinned,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CatalogPlan, LeadLayout};

    #[test]
    fn request_labels_are_wire_fields() -> Result<(), serde_json::Error> {
        let encoded = serde_json::to_value(super::templates())?;
        let fields: Vec<_> = encoded
            .as_array()
            .into_iter()
            .flatten()
            .map(|stage| {
                let get = |key: &str| stage.get(key).and_then(serde_json::Value::as_str).unwrap_or_default();
                (get("name"), get("label"))
            })
            .collect();
        assert_eq!(
            fields,
            [
                ("standard", "standard"),
                ("process", "process"),
                ("final", "finalAnswer"),
                ("forcedFinal", "forcedFinal"),
            ]
        );
        Ok(())
    }

    #[test]
    fn disclosure_stops_at_the_first_regular_tool() -> Result<(), String> {
        for eager in [false, true] {
            let layout = LeadLayout {
                after: 1,
                skills: 1,
                eager,
            };
            let dynamic = vec!["spawn_agent", "close_agent", "read", "never"];
            let schemas = layout.merge(vec!["base", "skill", "tail"], dynamic, |name| match *name {
                "never" => Err("unnecessary name read".to_owned()),
                other => Ok(Some(other.to_owned())),
            })?;
            let (first, second) = if eager {
                ("close_agent", "skill")
            } else {
                ("skill", "close_agent")
            };
            assert_eq!(schemas, ["base", "spawn_agent", first, second, "read", "never", "tail"]);
        }
        Ok(())
    }

    #[test]
    fn catalog_capture_distinguishes_static_and_dynamic() {
        assert!(!CatalogPlan::new(false, false, || true, || true).refresh);
        assert!(CatalogPlan::new(false, false, || false, || true).capture);
        assert!(CatalogPlan::new(true, true, || true, || false).measure_pinned);
        assert!(CatalogPlan::new(false, true, || true, || false).refresh);
    }
}
