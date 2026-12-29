//! A team transition emits typed publications. Only the wire adapter formats
//! them, including the compact success response for unobserved workers.
use super::super::{coordinator::Coordinator, failure::append_failure, local_loop::Waiting};
use super::{JsonSession, ManagedFault, MemberId, Step, WireFault};
use crate::run_engine::session::publication::Publication;

#[derive(Default)]
pub(in crate::run_engine::session::team_sessions) struct Shape<'a> {
    pub(super) private: bool,
    pub(in crate::run_engine::session::team_sessions) schemas: Option<&'a Coordinator>,
    pub(in crate::run_engine::session::team_sessions) waiting: Option<Waiting>,
}

impl<'a> Shape<'a> {
    pub(super) fn for_wave(
        private: bool,
        owner: Option<&'a Coordinator>,
        waiting: Option<Waiting>,
        wave: &Publication<'_>,
    ) -> Self {
        let schemas = owner.filter(|_| wave.model_request());
        Self {
            private,
            schemas,
            waiting,
        }
    }
}

/// Host sinks receive the same effects, waiting state and per-member faults.
pub(in crate::run_engine::session::team_sessions) trait Replies {
    fn member(&mut self, member: MemberId, wave: Publication<'_>, shape: Shape<'_>) -> Result<(), WireFault>;
    fn idle(&mut self, member: MemberId, remaining: Option<f64>) -> Result<(), ManagedFault>;
    fn park(&mut self, member: MemberId, waiting: Waiting) -> Result<(), ManagedFault>;
    fn failure(&mut self, member: MemberId, error: WireFault) -> Result<(), WireFault>;
    fn separate(&mut self) {}

    fn refuse(&mut self, (member, session): (MemberId, &mut JsonSession), error: WireFault) -> Result<(), WireFault> {
        if let Some(active) = &mut session.active {
            active.refuse(&error);
        }
        self.failure(member, error)
    }
}

impl Replies for String {
    fn separate(&mut self) {
        self.push(',');
    }

    fn failure(&mut self, member: MemberId, error: WireFault) -> Result<(), WireFault> {
        append_failure(self, member, error)
    }

    fn member(&mut self, member: MemberId, wave: Publication<'_>, shape: Shape<'_>) -> Result<(), WireFault> {
        let Shape {
            private,
            schemas,
            waiting,
        } = shape;
        let protected = wave.member_json(private)?;
        self.push('[');
        self.push_str(&member.0.to_string());
        self.push(',');
        let mut encoded = protected;
        if let Some(managed) = schemas {
            let schemas = managed.model_tools(member).collect::<Vec<_>>();
            encoded.pop();
            encoded.push_str(r#","modelTools":"#);
            encoded.push_str(&serde_json::to_string(&schemas).map_err(WireFault::Output)?);
            encoded.push('}');
        }
        if let Some(waiting) = waiting {
            encoded.pop();
            encoded.push_str(r#","waiting":"#);
            encoded.push_str(&serde_json::to_string(&waiting).map_err(WireFault::Output)?);
            encoded.push('}');
        }
        self.push_str(&encoded);
        self.push(']');
        Ok(())
    }

    fn park(&mut self, member: MemberId, waiting: Waiting) -> Result<(), ManagedFault> {
        let packet = serde_json::json!({"step":Step::default(),"waiting":waiting});
        self.push_str(&serde_json::to_string(&(member, packet)).map_err(WireFault::Output)?);
        Ok(())
    }

    fn idle(&mut self, member: MemberId, remaining: Option<f64>) -> Result<(), ManagedFault> {
        let receipt = serde_json::json!({"idle":true,"remaining":remaining});
        self.push_str(&serde_json::to_string(&(member, receipt)).map_err(WireFault::Output)?);
        Ok(())
    }
}
