//! Selection, visibility and access checks shared by fixed and live tool catalogs.
pub(crate) mod expand;
pub(crate) mod layers;
use super::{code_mode_access, valid_call_limit};
use crate::agent_loop::program_constants::MAX_PROGRAM_CALLS;

/// Diagnostic prefix for a grant reserved by the agent loop.
pub const RESERVED_CHILD: &str = "Cannot grant top-level control ";

/// Number of entries a caller can supply explicitly. An inherited catalog may contain more.
pub const ALLOW_ENTRIES: u16 = 64;
/// Maximum UTF-8 length of a source identifier.
pub const SOURCE_BYTES: u16 = 256;
/// Bound on the number of resolved children per program. Missing tools do not count.
pub const CHILDREN: u16 = 256;
/// Prefix for the name of a conflicting application tool.
pub const COLLISION: &str = "Code mode tool name already exists: ";
/// Session overrides cannot introduce new limits or raise existing ones.
pub const WIDER_LIMIT: &str = "Session widens code mode limit ";
/// A provider is mandatory when code mode is enabled.
pub const MISSING_PROVIDER: &str = "Code mode requires an executor provider";
/// A provider's tool must use the name agreed at registration.
pub const WRONG_NAME: &str = "Code mode provider returned the wrong tool name";
/// Forced choice diagnostics retain the original name, even for binding-specific string encodings.
pub const HIDDEN: (&str, &str) = ("toolChoice names ", ", hidden by code-only exposure");

/// A model can see granted children directly only with Both. Code mode defaults to CodeOnly.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ProgramExposure {
    /// Only the program may invoke its children. Narrowing cannot restore visibility.
    #[default]
    CodeOnly,
    /// Both ordinary tool calls and program children can reach the granted tools.
    Both,
}

impl ProgramExposure {
    /// Whether the granted children are removed from the model catalog.
    pub fn hides(self) -> bool {
        self == Self::CodeOnly
    }

    /// Read the public exposure spelling. An absent option is handled by the calling scope.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "code-only" => Some(Self::CodeOnly),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    /// Public spelling of the exposure option.
    pub fn name(self) -> &'static str {
        match self {
            Self::CodeOnly => "code-only",
            Self::Both => "both",
        }
    }

    /// Decide the session's exposure and child cap after checking individual selectors.
    pub fn check(self, outside: bool, calls: (Option<f64>, Option<f64>), base: Self) -> Result<(), &'static str> {
        let widens = self == Self::Both && base == Self::CodeOnly;
        if code_mode_access(outside, calls.0, calls.1, widens) {
            Ok(())
        } else {
            Err("Session widens code mode access")
        }
    }
}

/// Decide whether an executor is installed for a particular session.
pub fn enabled(registered: bool, requested: Option<bool>) -> Result<bool, &'static str> {
    match (registered, requested) {
        (false, Some(true)) => Err("Session cannot enable code mode"),
        (true, None | Some(true)) => Ok(true),
        _ => Ok(false),
    }
}

/// Check a session ceiling. A key absent on the agent cannot be added by the session.
pub fn within<T: PartialOrd>(base: Option<T>, requested: T) -> bool {
    base.is_some_and(|limit| requested <= limit)
}

/// Return the allowed option names at the indicated level.
pub fn fields(agent: bool) -> &'static [&'static str] {
    if agent {
        &["allow", "maxCalls", "exposure", "limits", "toolName", "provider"]
    } else {
        &["allow", "maxCalls", "exposure", "limits"]
    }
}

/// Tool name validation distinguishes a plain diagnostic from one with the caller's name attached.
pub enum NameFault {
    /// No valid tool name was supplied.
    Invalid(&'static str),
    /// The name belongs to an SDK control.
    Reserved(&'static str),
}

/// Validate the program tool name before checking the catalog.
pub fn check_name(nonempty: bool, reserved: bool) -> Result<(), NameFault> {
    if !nonempty {
        Err(NameFault::Invalid("Invalid toolName"))
    } else if reserved {
        Err(NameFault::Reserved("Reserved SDK control tool: "))
    } else {
        Ok(())
    }
}

/// Validate the child call cap. It must be positive and at most the SDK's per-program maximum.
pub fn call_cap(value: Option<f64>) -> Result<(), &'static str> {
    if value.is_some_and(|v| valid_call_limit(v, f64::from(MAX_PROGRAM_CALLS))) {
        Ok(())
    } else {
        Err("Invalid code mode maxCalls")
    }
}

/// An explicit source may include generated tools. Inherited sources omit them.
pub fn source_selects(explicit: bool, generated: bool) -> bool {
    explicit || !generated
}

/// A source can be narrowed to a literal name, still subject to the source at resolution.
pub fn narrows_source(literal: bool, same_source: bool) -> bool {
    literal || same_source
}

/// Nested programs and top-level controls cannot be granted as children.
pub fn callable(program: bool, control: bool) -> bool {
    !program && !control
}

/// Every constraint must match. A denial stops inspection before the next source is touched.
pub fn permitted<E>(scopes: impl IntoIterator<Item = Result<bool, E>>) -> Result<bool, E> {
    for scope in scopes {
        if !scope? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The cap applies to distinct, resolved tools at activation.
pub fn too_large(count: usize) -> Option<String> {
    (count > usize::from(CHILDREN)).then(|| format!("Program grant resolved to {count} tools (maximum {CHILDREN})"))
}

/// The scheduler reserves a slot for the parent beyond the permitted child calls.
pub fn admission_limit(maximum: f64) -> f64 {
    1.0 + maximum
}

/// The scopes intersect in order. Parent visibility cannot be widened by the session or a worker role.
pub struct Selection<T> {
    /// Selection used to enumerate program children.
    pub allow: T,
    /// Additional scopes that must accept each candidate.
    pub constraints: Vec<T>,
    /// An agent's original code-only selection remains hidden even when a session grants fewer children.
    pub inherited_hidden: Option<T>,
}

impl<T: Clone> Selection<T> {
    /// A missing session selection inherits all eligible agent tools.
    pub fn resolve(base: T, (allow, restrict): (T, bool), role: Option<T>, exposure: ProgramExposure) -> Self {
        let mut constraints = Vec::new();
        if restrict {
            constraints.push(base.clone());
        }
        constraints.extend(role);
        Self {
            allow,
            constraints,
            inherited_hidden: (exposure == ProgramExposure::CodeOnly).then_some(base),
        }
    }
}

/// Select an unmodified catalog, a fixed filter, or a live source-aware filter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogKind {
    /// All hidden selections are literals.
    Snapshot,
    /// A source in a grant or constraint can change between requests.
    Live,
}

/// Determine when to resolve grants without eagerly touching a caller's catalog.
pub fn catalog<T, E>(
    present: bool,
    filtered: bool,
    capture: impl FnOnce() -> Result<(T, bool), E>,
) -> Result<Option<(T, CatalogKind)>, E> {
    if !present || !filtered {
        return Ok(None);
    }
    let (value, sources) = capture()?;
    let kind = if sources {
        CatalogKind::Live
    } else {
        CatalogKind::Snapshot
    };
    Ok(Some((value, kind)))
}

/// A hidden forced tool cannot be sent to the model.
pub fn check_choice(hidden: bool) -> Result<(), (&'static str, &'static str)> {
    if hidden { Err(HIDDEN) } else { Ok(()) }
}

/// Native provider tools cannot be invoked by a host program.
pub fn check_native(selected: bool) -> Result<(), (&'static str, &'static str)> {
    if selected {
        Err(("Cannot grant native tool ", " to a program"))
    } else {
        Ok(())
    }
}

/// Check provider capability fields without calling the implementation.
pub enum ProviderField {
    /// Nonempty identifier.
    Id,
    /// Callable factory.
    CreateTool,
}

impl ProviderField {
    /// Check a single field in declaration order.
    pub fn check(self, present: bool) -> Result<(), &'static str> {
        match (self, present) {
            (_, true) => Ok(()),
            (Self::Id, false) => Err("Invalid code mode provider id"),
            (Self::CreateTool, false) => Err("Required capability method is absent"),
        }
    }
}

/// Dynamic limits must be valid positive safe integers before narrowing.
pub fn limit(value: Option<f64>) -> Result<(), &'static str> {
    if value.is_some_and(super::positive_safe_integer) {
        Ok(())
    } else {
        Err("Invalid code mode limit")
    }
}

/// Reserve a code-mode name before adding the program to the visible catalog.
pub fn reserve(taken: bool) -> Result<(), &'static str> {
    if taken { Err(COLLISION) } else { Ok(()) }
}

/// Prefer an explicit provider. An enabled agent must have either it or a runtime default.
pub fn provider<T>(
    explicit: Option<T>,
    runtime: T,
    available: impl FnOnce(&T) -> bool,
) -> Result<T, (&'static str, &'static str)> {
    let chosen = explicit.unwrap_or(runtime);
    if available(&chosen) {
        Ok(chosen)
    } else {
        Err(("CODE_MODE_EXECUTOR_MISSING", MISSING_PROVIDER))
    }
}

/// A literal grant cannot refer to a top-level SDK control.
pub fn child(reserved: bool) -> Result<(), &'static str> {
    if reserved { Err(RESERVED_CHILD) } else { Ok(()) }
}

/// Source selectors have exactly one own property, the source name.
pub fn selector(single: bool) -> Result<(), &'static str> {
    if single {
        Ok(())
    } else {
        Err("Expected a single source selector in allow")
    }
}
