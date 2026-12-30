pub mod advanced_journal;
mod delivery;
mod fetch;
pub mod filesystem;
pub(crate) mod otel;
mod recovery;
pub mod runtime_journal;
pub(crate) mod storage;
pub mod trace;

use crate::io::bridge::sync_policy::{Fault, Host};
use serde_json::Value;

pub use crate::testkit::run_generation;
pub use delivery::{commit, deliver};
pub use fetch::{
    remote::{FetchOptions, FetchPolicy},
    send,
};
pub use recovery::recover;
pub use storage::transact;

pub fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation.split_once('.').map(|(area, _)| area) {
        Some("otel") => otel::dispatch(operation, input, host),
        Some("fetch") => fetch::policy(operation, input, host),
        Some("journal" | "browser" | "storage") => storage::dispatch(operation, input, host),
        Some("testkit") => crate::testkit::dispatch(operation, input, host),
        _ => Err(Fault::invalid("unknown companion policy operation")),
    }
}
