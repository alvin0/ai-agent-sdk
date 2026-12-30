//! Core regression test for the cost of a projection without a step handler.
#[test]
fn only_a_step_callback_gets_a_snapshot_when_the_optimizer_runs() -> Result<(), Box<dyn std::error::Error>> {
    use ai_agent_sdk::core::{
        memory::archive::Projection,
        run_engine::agent::{Definition, Moment, RunInput, Session},
    };
    let now = || Moment {
        at: "2026-01-01T00:00:00.000Z".into(),
        elapsed_ms: 0.0,
    };
    for before_step in [true, false] {
        let definition = Definition {
            id: "demo".into(),
            provider: "mock".into(),
            model: "test".into(),
            callbacks: ai_agent_sdk::core::run_engine::agent::Callbacks {
                before_step,
                projection: Projection::Messages,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut session = Session::open(&definition, now())?;
        let packet = session.start(RunInput {
            input: "hello".into(),
            run_id: "r1".into(),
            trace_id: "t1".into(),
            turn_trace_id: "turn1".into(),
            span_id: "1234567890abcdef".into(),
            started: now(),
            stream: true,
        })?;
        let frame = packet.hook.ok_or("expected step effect")?;
        assert_eq!(!frame.snapshot.entries().is_empty(), before_step);
    }
    Ok(())
}
