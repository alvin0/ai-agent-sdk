//! Builders capture resources. The core validates definitions and selects all work.
pub mod approval;
mod callbacks;
pub mod execution;
pub use callbacks::inbox::{InteractiveUserInputBroker, UserInputSubscription};
pub use callbacks::{CheckpointContext, CheckpointRequest, NextDecision, ToolInterceptor};
mod estimation;
pub(crate) mod lifecycle;
pub use estimation::{UsageEstimationInput, UsageEstimator, UsagePolicy};
mod cancellation;
pub(crate) mod clock;
mod compact;
mod optimizer;
pub use optimizer::ContextOptimizer;
pub mod context;
mod direct;
pub use direct::{DirectRun, run_agent, run_turn};
mod definitions;
mod evidence;
mod program;
mod providers;
pub use evidence::{EvidenceReducer, reduce_evidence};
mod standalone;
pub use standalone::ContextCompactor;
mod retry;
mod run;
mod snapshot;
mod spill;
mod store;
pub use store::{MemoryStore, StoreFuture};
pub mod team;
mod tools;
mod work;

use crate::core::run_engine::agent::{self, Definition, RequestTemplate};
use crate::{Clock, Error, Limits, Message, Model, Random, Report, Tool, runtime::Gate};
use std::{collections::HashMap, sync::Arc};

pub use retry::RequestError;
pub use run::{ProgramHost, Run, Session};

type Tools = HashMap<String, Arc<dyn Tool>>;

/// A validated, reusable agent definition and its tool implementations.
#[derive(Clone)]
pub struct Agent {
    definition: Arc<Definition>,
    tools: Arc<Tools>,
    programs: Arc<[crate::code_mode::AgentProgram]>,
}

impl Agent {
    /// Begin defining an agent.
    pub fn builder(id: impl Into<String>) -> AgentBuilder {
        AgentBuilder {
            definition: Definition::new(id.into()),
            tools: Vec::new(),
            programs: Vec::new(),
        }
    }

    /// Configure a new conversation with independent history.
    pub fn session(&self) -> SessionBuilder {
        SessionBuilder {
            agent: self.clone(),
            providers: providers::Providers::default(),
            owner: None,
            on_error: None,
            usage: UsagePolicy::default(),
            store: None,
            spill: None,
            handlers: callbacks::Handlers::default(),
            options: self.definition.session_options(),
            clock: Arc::new(clock::System::default()),
            random: Arc::new(clock::Entropy),
        }
    }
}

/// Builder for an agent and its capabilities.
pub struct AgentBuilder {
    definition: Definition,
    tools: Vec<Arc<dyn Tool>>,
    programs: Vec<crate::code_mode::AgentProgram>,
}

impl AgentBuilder {
    /// Set the final answer format. No constraint by default.
    pub fn output_format(mut self, format: crate::OutputFormat) -> Self {
        self.definition.output_format = Some(format);
        self
    }

    /// Add provider-executed tools such as web search. Empty by default.
    pub fn native_tools(mut self, tools: impl Into<Arc<[crate::NativeTool]>>) -> Self {
        self.definition.native_tools = tools.into();
        self
    }

    /// Restrict model tool selection. By default let the provider decide.
    pub fn tool_choice(mut self, choice: crate::ToolChoice) -> Self {
        self.definition.tool_choice = Some(choice);
        self
    }

    /// Supply public HTTP headers and JSON body overrides. No extensions by default.
    pub fn provider_options(mut self, options: crate::ProviderOptions) -> Self {
        self.definition.provider_options = Some(Arc::new(options));
        self
    }

    /// Configure summaries, or disable compaction with None. Automatic by default.
    /// Without a window or input budget only provider overflow triggers automatic compaction.
    pub fn compaction(mut self, policy: Option<crate::Compaction>) -> Self {
        self.definition.compaction = policy;
        self
    }

    /// Request a provider-specific reasoning effort. The provider chooses by default.
    pub fn effort(mut self, effort: &str) -> Self {
        self.definition.effort = Some(effort.to_owned());
        self
    }

    /// Limit the output of each model call. Unset by default. The run's total budget is independent.
    pub fn max_tokens(mut self, tokens: u32) -> Self {
        self.definition.max_tokens = Some(tokens);
        self
    }

    /// Set the model's context size in tokens. Unset by default.
    pub fn context_window(mut self, tokens: u32) -> Self {
        self.definition.context_window = Some(tokens);
        self
    }

    /// Select the provider and model for this agent.
    pub fn model(mut self, provider: impl Into<String>, model: impl Into<String>) -> Self {
        self.definition.provider = provider.into();
        self.definition.model = model.into();
        self
    }

    /// Set the application instructions.
    pub fn instructions(mut self, instructions: impl Into<String>) -> Self {
        self.definition.instructions = instructions.into();
        self
    }

    /// Validate before opening a session.
    pub fn build(mut self) -> Result<Agent, Error> {
        self.definition.programs = self.programs.iter().map(|p| p.policy.clone()).collect();
        let programs = self
            .programs
            .iter()
            .map(|p| (p.policy.schema(), crate::ToolBudget::default()));
        let tools = self.tools.iter().map(|tool| (tool.schema(), tool.budget()));
        self.definition.catalog(tools.chain(programs));
        self.capture_outputs();
        self.definition.check_programs()?;
        self.definition.validate()?;
        let names = self.definition.tools.iter().map(|schema| schema.name.clone());
        let tools = names.zip(self.tools).collect();
        Ok(Agent {
            definition: Arc::new(self.definition),
            tools: Arc::new(tools),
            programs: self.programs.into(),
        })
    }
}

/// A set of host resources for one session.
pub struct SessionBuilder {
    owner: Option<Arc<Gate>>,
    agent: Agent,
    providers: providers::Providers,
    usage: UsagePolicy,
    on_error: Option<retry::Handler>,
    store: Option<(crate::StoreOptions, Arc<dyn MemoryStore>)>,
    spill: Option<Arc<dyn crate::spill::SpillStore>>,
    handlers: callbacks::Handlers,
    options: agent::SessionOptions,
    clock: Arc<dyn Clock>,
    random: Arc<dyn Random>,
}

impl SessionBuilder {
    /// Configure summaries, or disable compaction with None. Automatic by default.
    /// Without a window or input budget only provider overflow triggers automatic compaction.
    pub fn compaction(mut self, policy: Option<crate::Compaction>) -> Self {
        Arc::make_mut(&mut self.agent.definition).compaction = policy;
        self
    }

    /// Set the model's context size in tokens. Unset by default.
    pub fn context_window(mut self, tokens: u32) -> Self {
        Arc::make_mut(&mut self.agent.definition).context_window = Some(tokens);
        self
    }

    pub(crate) fn managed(mut self, owner: Arc<Gate>, runtime: crate::runtime::Runtime) -> Self {
        self.owner = Some(owner);
        self.providers.runtime = Some(runtime);
        self
    }

    /// Register a provider by the route used in the definition.
    pub fn model_provider(mut self, provider: impl Into<String>, model: impl Model + 'static) -> Self {
        self.providers.register(provider.into(), Arc::new(model));
        self
    }

    /// Bound the ledger for each run of this session. No caps are set by default.
    pub fn ledger_limits(mut self, limits: crate::LedgerLimits) -> Self {
        self.options.ledger_limits = Some(limits);
        self
    }

    /// Override individual limits for this session.
    pub fn limits(mut self, limits: Limits) -> Self {
        self.options.limits = limits;
        self
    }

    /// Replace older images with text. By default all images are kept in requests and history.
    pub fn image_retention(mut self, policy: crate::ImageRetention) -> Self {
        self.options.image_retention = Some(policy);
        self
    }

    /// Bound the journal before opening or restoring a session. Omitted fields use HistoryLimits defaults.
    pub fn history_limits(mut self, limits: crate::HistoryLimits) -> Self {
        self.options.history_limits = limits;
        self
    }

    /// Override task memory for this session.
    pub fn memory(mut self, enabled: bool) -> Self {
        self.options.memory = Some(enabled);
        self
    }

    /// Supply a clock for timestamps and elapsed time samples.
    pub fn clock(mut self, clock: impl Clock + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    /// Supply a source of run, trace and span identities.
    pub fn random(mut self, random: impl Random + 'static) -> Self {
        self.random = Arc::new(random);
        self
    }

    /// Resolve the provider and allocate the conversation.
    pub fn open(self) -> Result<Session, Error> {
        self.open_with(None)
    }

    /// Attach a journal by value. Its own storage limits remain in effect.
    /// An explicit image policy replaces the journal policy. The default leaves it in place.
    pub fn open_with_history(self, history: crate::History) -> Result<Session, Error> {
        self.initialize(|definition, now| agent::Session::with_history(definition, now, history))
    }

    fn open_with(self, snapshot: Option<agent::SessionSnapshot>) -> Result<Session, Error> {
        self.initialize(|definition, now| match snapshot {
            Some(saved) => agent::Session::restore(definition, now, saved),
            None => agent::Session::open(definition, now),
        })
    }

    fn initialize(
        self,
        open: impl FnOnce(&Definition, agent::Moment) -> Result<agent::Session, Error>,
    ) -> Result<Session, Error> {
        let Prepared {
            mut resources,
            definition,
            store,
        } = self.prepare()?;
        let mut state = open(&definition, resources.clock.now())?;
        if let Some(options) = store {
            state.bind_store(options)?;
        }
        state.bind_requests(&mut resources.requests, &clock::Entropy)?;
        Ok(Session { state, resources })
    }

    fn prepare(self) -> Result<Prepared, Error> {
        self.prepare_for(true)
    }

    fn prepare_for(self, with_models: bool) -> Result<Prepared, Error> {
        if let Some(owner) = &self.owner {
            owner.check()?;
        }
        let options = self.options.with_user_input(self.handlers.ask.is_some());
        let mut settings = self.agent.definition.resolve_options(options)?;
        settings.callbacks = self.handlers.profile();
        settings.lifecycle = self.handlers.registrations()?;
        settings.on_request_error = self.on_error.is_some();
        let mut tools = self.agent.tools;
        spill::attach(&self.spill, &mut settings, &mut tools)?;
        let estimator = self.usage.bind(&mut settings)?;
        let definition = Arc::new(settings);
        definition.validate()?;
        let resolve = |name: &str| self.providers.resolve(name);
        let (model, summary) = if with_models {
            let model = definition.require_provider(resolve(&definition.provider))?;
            let summary = definition.summary_provider(resolve)?.unwrap_or_else(|| model.clone());
            (Some(model), Some(summary))
        } else {
            (None, None)
        };
        let (options, store) = self.store.unzip();
        let resources = Resources {
            programs: crate::code_mode::AgentProgram::bind(self.agent.programs, &definition.programs),
            estimator,
            providers: self.providers,
            store,
            owner: self.owner,
            tools,
            spill: self.spill,
            clock: self.clock,
            random: self.random,
            model,
            summary,
            on_error: self.on_error,
            handlers: self.handlers,
            requests: RequestTemplate::new(definition.clone())?,
        };
        Ok(Prepared {
            resources,
            definition,
            store: options,
        })
    }
}

struct Prepared {
    resources: Resources,
    definition: Arc<Definition>,
    store: Option<crate::StoreOptions>,
}

struct Resources {
    estimator: Option<UsageEstimator>,
    providers: providers::Providers,
    spill: Option<Arc<dyn crate::spill::SpillStore>>,
    store: Option<Arc<dyn MemoryStore>>,
    owner: Option<Arc<Gate>>,
    tools: Arc<Tools>,
    programs: Arc<[crate::code_mode::AgentProgram]>,
    model: Option<Arc<dyn Model>>,
    summary: Option<Arc<dyn Model>>,
    on_error: Option<retry::Handler>,
    handlers: callbacks::Handlers,
    requests: RequestTemplate,
    clock: Arc<dyn Clock>,
    random: Arc<dyn Random>,
}

impl Session {
    /// Finish using this session and recover the committed journal. Use a snapshot to keep task memory too.
    pub fn into_history(self) -> crate::History {
        self.state.into_history()
    }

    /// Inspect all committed entries in sequence order. Hidden entries remain available.
    pub fn history_entries(&self) -> impl DoubleEndedIterator<Item = &crate::HistoryEntry> {
        self.state.history_entries()
    }

    /// Inspect visible messages with their durable sequence numbers, in model order.
    pub fn history_surface(&self) -> impl DoubleEndedIterator<Item = crate::HistorySurfaceNode<'_>> {
        self.state.history_surface()
    }

    /// Number of replacements, including restored ones. Initially zero.
    pub fn history_generation(&self) -> u32 {
        self.state.history_generation()
    }

    /// Image counts since opening or restoring this session. None if retention is disabled.
    pub fn image_retention_stats(&self) -> Result<Option<crate::ImageRetentionSnapshot>, Error> {
        self.state.image_retention_stats()
    }

    /// Borrow the committed transcript between runs.
    pub fn history(&self) -> &[Arc<Message>] {
        self.state.history()
    }

    /// Inspect the last run even after failure or cancellation.
    pub fn last_report(&self) -> Option<&Report> {
        self.state.last_report()
    }
}
