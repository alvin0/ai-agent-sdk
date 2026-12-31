use super::{Definition, Delivery, Error, Limits, Member, Moment, Settings, Task, Team};
use crate::run_engine::{Effect, agent::RunInput};

fn now() -> Moment {
    Moment {
        at: "2026-01-01T00:00:00Z".into(),
        elapsed_ms: 0.0,
    }
}

fn input() -> RunInput {
    RunInput {
        input: String::new().into(),
        run_id: "r1".into(),
        trace_id: "t1".into(),
        turn_trace_id: "turn1".into(),
        span_id: "1234567890abcdef".into(),
        started: now(),
        stream: false,
    }
}

fn team() -> Result<Team, Error> {
    let definition = Definition {
        id: "agent".into(),
        provider: "offline".into(),
        model: "gpt-6-luna".into(),
        ..Default::default()
    };
    let settings = Settings {
        generated: false,
        lead_conversation_id: None,
        factories: Default::default(),
        memory_store: None,
        board_store: None,
        options: Default::default(),
        id: "team".into(),
        seed: "0123456789abcdef0123456789abcdef".into(),
        lead: "lead".into(),
        limits: Limits {
            workers: Some(1),
            ..Default::default()
        },
    };
    Team::open((&definition, &definition), settings, now())
}

fn task(name: &str) -> Task {
    Task {
        name: name.into(),
        task: "Read this".into(),
        ..Default::default()
    }
}

#[test]
fn worker_reservation_applies_to_the_entire_generation() -> Result<(), Error> {
    let mut owner = team()?;
    let (worker, batch) = owner.spawn(task("reader"), now())?;
    assert_eq!(batch.ready, [worker]);
    assert_eq!(owner.member("reader"), Some(worker));
    assert_eq!(owner.member("lead"), Some(Member::lead()));
    let mut work = owner.start(worker, input())?;
    let dispatch = work.dispatches.pop().ok_or_else(|| Error::host("no member reply"))?;
    assert_eq!(dispatch.member, worker);
    assert!(matches!(dispatch.packet?.effects.as_slice(), [Effect::Model { .. }]));
    assert!(owner.spawn(task("copy"), now()).is_err());
    let delivery = owner.send(("lead", "reader"), "notice".into(), (Delivery::Wake, now()))?;
    assert!(delivery.ready.is_empty());
    owner.begin_close(worker)?;
    owner.interrupt(worker, (now(), "closed".into()), (None, false))?;
    let done = owner.close(worker, now())?;
    assert!(done.removed.iter().any(|entry| entry.same_session(worker)));
    assert!(owner.member("reader").is_none());
    let (next, _) = owner.spawn(task("copy"), now())?;
    assert_ne!(next, worker);
    owner.begin_dispose(now())?;
    owner.finish_dispose(now())?;
    assert_eq!(owner.members().count(), 0);
    Ok(())
}
