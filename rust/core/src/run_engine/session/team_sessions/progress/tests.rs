use super::{Effect, Facts, Fault, Limits, Progress, ScheduleId, Stop, Targets, Ticket};

fn facts(now: f64) -> Facts {
    Facts {
        now,
        closed: false,
        cancelled: false,
        lead_alive: true,
        busy: true,
    }
}

fn replaced_schedule() -> Result<Progress, Fault> {
    let mut progress = Progress::new(true, Limits::default())?;
    assert!(progress.begin().is_none());
    let first = progress.configure(5_000.0, Targets::Everyone, (facts(100.0), "2026-01-01T00:00:00Z"))?;
    assert!(matches!(
        first.as_slice(),
        [Effect::Arm {
            schedule: ScheduleId(1),
            delay_ms: 5_000.0,
            ..
        }]
    ));
    let update = progress.configure(6_000.0, Targets::Everyone, (facts(200.0), "2026-01-01T00:00:00Z"))?;
    assert!(matches!(
        update.as_slice(),
        [
            Effect::Stop {
                reason: Stop::Replaced,
                ..
            },
            Effect::Arm {
                schedule: ScheduleId(2),
                ..
            }
        ]
    ));
    Ok(progress)
}

#[test]
fn stale_timers_and_delivery_receipts_cannot_revive_a_replaced_schedule() -> Result<(), Fault> {
    let mut progress = replaced_schedule()?;
    assert!(progress.tick(Ticket(0), facts(5_100.0))?.is_none());
    assert!(matches!(
        progress.tick(Ticket(1), facts(6_200.0))?,
        Some(Effect::Deliver { frame, .. }) if frame.reports_sent == 1
    ));
    assert!(progress.acknowledged(Ticket(0), (true, 6_200.0))?.is_none());
    assert!(matches!(
        progress.stop(Stop::Host),
        Some(Effect::Stop { frame, .. }) if frame.reports_sent == 0
    ));
    assert!(progress.acknowledged(Ticket(2), (true, 6_250.0))?.is_none());
    assert!(matches!(
        progress.configure(6_000.0, Targets::Everyone, (facts(6_300.0), "2026-01-01T00:00:00Z")),
        Err(Fault::Blocked(Stop::Host))
    ));
    Ok(())
}
