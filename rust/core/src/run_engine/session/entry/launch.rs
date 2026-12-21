//! Admission chooses delivery before exposing the synchronous stream.
use super::{Invocation, leases};
use crate::run_engine::host_executor::{HostAction, HostOperation, WireAction};
pub(super) type Launch = WireAction<&'static str, [(); 0]>;
pub(super) struct Entry<'a>(pub &'a Invocation);
impl HostOperation for Entry<'_> {
    type Receipt = bool;
    type Effect = Launch;
    type Error = ();
    type Output = ();
    fn resume(&mut self, callback: bool) -> HostAction<Launch, (), ()> {
        let f = self.0;
        match leases::session_route([f.active, f.observer, f.stream, callback]) {
            _ if f.inject => HostAction::Finish(()),
            _ if f.compact && (f.active || f.running) => HostAction::Throw(()),
            _ if f.compact => HostAction::Finish(()),
            "busy" => HostAction::Throw(()),
            "stream" => HostAction::Finish(()),
            key => HostAction::Effect(Launch::call(key, [])),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pending_publication_preempts_observation() {
        let mut lease = Invocation::default();
        assert!(matches!(
            Entry(&lease).resume(true),
            HostAction::Effect(Launch::CallUser { key: "observe", .. })
        ));
        lease.observer = true;
        assert!(matches!(Entry(&lease).resume(true), HostAction::Throw(())));
        lease.inject = true;
        assert!(matches!(Entry(&lease).resume(false), HostAction::Finish(())));
    }
}
