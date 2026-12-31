//! Report transitions at a monotonic instant. The portable timer owns the remaining budget.
use crate::core::tool::waits::{ProgramTimer, TimerAction};
use std::time::Duration;
use tokio::{
    sync::watch,
    time::{Instant, sleep_until},
};

pub(super) struct State {
    start: Instant,
    pub(super) alarm: Option<Instant>,
    timer: ProgramTimer,
}

pub(super) type Clock = watch::Sender<State>;

pub(super) fn open(limit: Duration) -> (Clock, watch::Receiver<State>) {
    let start = Instant::now();
    watch::channel(State {
        start,
        alarm: Some(start + limit),
        timer: ProgramTimer::new(limit.as_secs_f64() * 1000.0, 0.0),
    })
}

pub(super) fn update(clock: &Clock, waiting: bool) {
    clock.send_if_modified(|state| {
        let now = Instant::now();
        let at = now.duration_since(state.start).as_secs_f64() * 1000.0;
        state.alarm = match state.timer.observe(waiting, at) {
            TimerAction::Ignore => return false,
            TimerAction::Pause => None,
            TimerAction::Expire => Some(now),
            TimerAction::Arm(ms) => Some(now + Duration::from_secs_f64(ms / 1000.0)),
        };
        true
    });
}

pub(super) async fn elapsed(mut receiver: watch::Receiver<State>) {
    loop {
        let alarm = receiver.borrow_and_update().alarm;
        tokio::select! {
            biased;
            changed=receiver.changed()=>if changed.is_err(){return},
            ()=async{if let Some(time)=alarm{sleep_until(time).await}}, if alarm.is_some()=>return,
        }
    }
}
