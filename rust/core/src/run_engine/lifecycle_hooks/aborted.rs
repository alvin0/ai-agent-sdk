//! An abort reaches the lifecycle hooks that run, and then the hook of the SDK around them.
use super::{dispatch::Wave, work::Next};
use crate::run_engine::{AgentRun, Phase, Step, observation::hooks::Hook, report::Status};

/// Which operation around the lifecycle hooks ends with them.
enum Around {
    /// A hook of the turn that counts when it starts.
    Open,
    /// A hook of the turn that counted already.
    Counted,
    /// A tool call.
    Tool,
    /// None. The turn ended before the hooks started.
    Nothing,
}

impl AgentRun {
    /// Count the hooks that the abort cut off. Returns how many of them the application
    /// registered, and whether a hook of the turn ran around them.
    pub(in crate::run_engine) fn cut_off_lifecycle_hooks(&mut self, step: &mut Step) -> (u64, bool) {
        let Some((wave, around)) = self.running_lifecycle_hooks(step) else {
            return (0, false);
        };
        let run = self.lifecycle.as_ref();
        let handlers = run.map(|run| run.registry.cut_off(&wave)).unwrap_or_default();
        let count = handlers.len() as u64;
        if matches!(around, Around::Open) {
            self.told.imply(Hook::BeforeStep);
        }
        self.account_hooks(vec![handlers]);
        match around {
            Around::Open => self.tallies.hooks.record(Status::Aborted),
            Around::Counted => self.tallies.hooks.change_last(Status::Aborted),
            Around::Tool | Around::Nothing => return (count, false),
        }
        self.told.cut_off_around();
        (count, true)
    }

    fn running_lifecycle_hooks(&mut self, step: &mut Step) -> Option<(Wave, Around)> {
        if let Some(wave) = self.lifecycle.as_mut()?.result_wave.take() {
            // The hook after a tool batch counts with its own effect.
            return Some((wave, Around::Tool));
        }
        match std::mem::replace(&mut self.phase, Phase::Ready) {
            Phase::InspectPrompt(pending) => {
                let around = match pending.next {
                    Next::Project { .. } => Around::Counted,
                    Next::Begin => Around::Open,
                };
                Some((pending.wave, around))
            }
            Phase::LifecycleStop(pending) => Some((pending.wave, Around::Counted)),
            Phase::Notifying(pending) => {
                let around = match &pending.phase {
                    _ if pending.ended() => Around::Nothing,
                    // The call that the notice was about goes on until the abort reaches it.
                    Phase::ScheduledTools(_) => Around::Tool,
                    _ => Around::Open,
                };
                self.phase = pending.phase;
                // The end that the turn had already stays.
                step.done = pending.done;
                step.events.extend(pending.said);
                Some((pending.wave, around))
            }
            phase => {
                let wave = match &phase {
                    Phase::ScheduledTools(tools) => {
                        tools.authorization.as_ref().and_then(|(policy, _)| policy.waits_for())
                    }
                    _ => None,
                };
                let running = wave.map(|wave| (wave.clone(), Around::Tool));
                self.phase = phase;
                running
            }
        }
    }
}
