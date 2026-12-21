use super::super::{HostError, LogLevel};
use std::rc::Rc;

type Random = Box<dyn Fn(&mut [u8]) -> Result<(), HostError>>;
type Log = Box<dyn Fn(LogLevel, &str)>;

/// Inline host functions that can be called during a single task poll.
pub struct SyncEffects {
    pub now: Box<dyn Fn() -> f64>,
    pub monotonic: Box<dyn Fn() -> f64>,
    pub random: Random,
    pub log: Log,
}

impl SyncEffects {
    /// Adapt the JS binding's synchronous dispatcher to typed host functions.
    pub fn from_dispatch(
        dispatch: impl Fn(&str, &str) -> Result<String, String> + 'static,
        random: impl Fn(usize) -> Result<Vec<u8>, String> + 'static,
    ) -> Self {
        let dispatch = Rc::new(dispatch);
        let clock = |kind| {
            let dispatch = Rc::clone(&dispatch);
            Box::new(move || {
                dispatch(kind, "")
                    .ok()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(f64::INFINITY)
            }) as Box<dyn Fn() -> f64>
        };
        let now = clock("now");
        let monotonic = clock("monotonic");
        let log = Rc::clone(&dispatch);
        Self {
            now,
            monotonic,
            random: Box::new(move |output| {
                let bytes = random(output.len()).map_err(HostError::Other)?;
                if output.len() != bytes.len() {
                    return Err(HostError::Other("unexpected random byte count".into()));
                }
                output.copy_from_slice(&bytes);
                Ok(())
            }),
            log: Box::new(move |level, message| {
                let kind = match level {
                    LogLevel::Trace => "trace",
                    LogLevel::Debug => "debug",
                    LogLevel::Info => "info",
                    LogLevel::Warn => "warn",
                    LogLevel::Error => "error",
                };
                let _ = log(kind, message);
            }),
        }
    }
}
