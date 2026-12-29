//! An in-process sink gets ordered model effects, including a per-member
//! rejection in the middle of a batch. No wire object is involved.
use super::super::{Generation, SessionConfig, local_loop::Waiting};
use super::codec::Incoming;
use super::{Command, JsonSession, JsonTeamSessions, ManagedFault, MemberId, Replies, Shape, WireFault};
use crate::run_engine::{
    Effect, Fault,
    session::{Input, Start, publication},
};

struct Begin(MemberId, Generation);

impl Incoming for Begin {
    fn member(&self) -> MemberId {
        self.0
    }
    fn generation(&self) -> Option<Generation> {
        Some(self.1)
    }
    fn decode(self, _: &JsonSession) -> Result<Command, WireFault> {
        let input = Start {
            run_id: "0123456789abcdef0123456789abcdef".into(),
            trace_id: "0123456789abcdef0123456789abcdef".into(),
            input: Some(Input::Text(format!("task {}", self.0.0))),
            ..Start::default()
        };
        Ok(Command::Start { member: self.0, input })
    }
}

#[derive(Default)]
struct Trace(Vec<(MemberId, bool)>);

impl Replies for Trace {
    fn member(&mut self, member: MemberId, wave: publication::Publication<'_>, _: Shape<'_>) -> Result<(), WireFault> {
        let packet = publication::owned(wave)?;
        assert!(matches!(packet.effects.as_slice(), [Effect::Model { .. }]));
        self.0.push((member, true));
        Ok(())
    }
    fn failure(&mut self, member: MemberId, error: WireFault) -> Result<(), WireFault> {
        assert!(matches!(error, WireFault::Run(Fault::CompletionOrder)));
        self.0.push((member, false));
        Ok(())
    }
    fn idle(&mut self, _: MemberId, _: Option<f64>) -> Result<(), ManagedFault> {
        Err(WireFault::Run(Fault::Finished).into())
    }
    fn park(&mut self, _: MemberId, _: Waiting) -> Result<(), ManagedFault> {
        Err(WireFault::Run(Fault::Finished).into())
    }
}

#[test]
fn stale_receipt_cannot_consume_the_other_members_work() -> Result<(), ManagedFault> {
    let mut team = JsonTeamSessions::default();
    let members = [MemberId(3), MemberId(5), MemberId(2)];
    for member in members {
        let config = SessionConfig {
            provider: "offline".into(),
            model: "gpt-6-luna".into(),
            max_parallel: 1,
            ..SessionConfig::default()
        };
        team.0
            .sessions
            .insert(member, Box::new(JsonSession::from_config(config)?));
    }
    let [a, b, c] = members;
    let commands = team.decode_commands(vec![
        Begin(a, Generation::default()),
        Begin(
            b,
            Generation::default()
                .checked_next()
                .ok_or(WireFault::Run(Fault::Finished))?,
        ),
        Begin(c, Generation::default()),
    ])?;
    let mut trace = Trace::default();
    assert!(team.advance_members(commands, &mut trace)?.is_empty());
    assert_eq!(trace.0, [(a, true), (b, false), (c, true)]);
    Ok(())
}
