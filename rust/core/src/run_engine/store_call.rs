//! A synchronous store port. Only a numeric address survives the carrier call.
use super::{
    Fault,
    wire::{WireFault, decode, encode},
};
use serde::{Serialize, de::DeserializeOwned};
use std::cell::Cell;

type Port = Box<dyn Fn(u32, &'static str, &str) -> Option<String>>;

thread_local! {
    static ACTIVE: Cell<Option<Port>> = const { Cell::new(None) };
}

struct Restore(Option<Port>);
impl Drop for Restore {
    fn drop(&mut self) {
        ACTIVE.set(self.0.take());
    }
}

#[cfg(feature = "js-glue")]
pub(crate) fn during<T>(port: Port, operation: impl FnOnce() -> T) -> T {
    let _restore = Restore(ACTIVE.replace(Some(port)));
    operation()
}

pub(super) fn call<T: DeserializeOwned>(
    address: u32,
    method: &'static str,
    args: &impl Serialize,
) -> Result<T, WireFault> {
    let packet = encode(args)?;
    // A store can itself run another engine. It cannot borrow our port.
    let restore = Restore(ACTIVE.take());
    let reply = restore.0.as_ref().and_then(|port| port(address, method, &packet));
    decode(&reply.ok_or(WireFault::Run(Fault::HostFailure))?)
}

pub(super) fn failure() -> Result<super::Reason, WireFault> {
    let error = call(0, "storeError", &[(); 0])?;
    Ok(super::Reason::HostFailure { error })
}
