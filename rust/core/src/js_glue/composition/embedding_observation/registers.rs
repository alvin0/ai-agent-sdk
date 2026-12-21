//! Bind opaque identities as host arguments. A Rust closure capturing a strong
//! reference to the port, scope or backend span can form an uncollectable
//! cycle if the port keeps a context. The callback instead borrows these
//! registers for one invocation. The host can collect the entire graph.
use super::{Js, JsResult, Observer, Span};

impl<J: Js> Observer<J> {
    pub(super) fn bind<const N: usize>(
        &self,
        slots: [J::Value; N],
        invoke: impl Fn(Self, [J::Value; N], [J::Value; 2]) -> JsResult<J> + 'static,
    ) -> JsResult<J> {
        self.bind_slots(slots, move |owner, args, input| {
            let slots: &[J::Value; N] = args
                .try_into()
                .map_err(|_| owner.js.error("TypeError", "Missing observation registers"))?;
            invoke(owner, slots.clone(), input)
        })
    }

    fn bind_slots(
        &self,
        extra: impl IntoIterator<Item = J::Value>,
        invoke: impl Fn(Self, &[J::Value], [J::Value; 2]) -> JsResult<J> + 'static,
    ) -> JsResult<J> {
        let js = self.js;
        let inactive = self.inactive;
        let local = self.local.clone();
        let extra: Vec<_> = extra.into_iter().collect();
        let count = extra.len();
        let mut registers = vec![
            self.scope.clone(),
            self.supplied.clone(),
            self.port.clone(),
            self.resource.clone(),
            self.run_id.clone(),
            self.state.clone(),
        ];
        registers.extend(extra);
        js.bind_slots(&self.hooks, &registers, move |js, hooks, args| {
            let [scope, supplied, port, resource, run_id, state, rest @ ..] = args else {
                return Err(js.error("TypeError", "Missing observation capabilities"));
            };
            let owner = Self {
                js,
                inactive,
                local: local.clone(),
                hooks,
                scope: scope.clone(),
                supplied: supplied.clone(),
                port: port.clone(),
                resource: resource.clone(),
                run_id: run_id.clone(),
                state: state.clone(),
            };
            let Some((slots, input)) = rest.split_at_checked(count) else {
                return Err(js.error("TypeError", "Missing observation registers"));
            };
            let values = std::array::from_fn(|i| input.get(i).cloned().unwrap_or_else(|| js.undefined()));
            invoke(owner, slots, values)
        })
    }
}

impl<J: Js> Span<J> {
    pub(super) fn terminal<const N: usize>(
        &self,
        extra: [J::Value; N],
        invoke: impl Fn(Self, [J::Value; N], [J::Value; 2]) -> JsResult<J> + 'static,
    ) -> JsResult<J> {
        let kind = self.kind;
        let js = self.js;
        let slots = [
            self.facts.clone(),
            self.span.clone(),
            self.receiver.clone(),
            self.end.clone(),
            self.start.clone(),
            self.started_at.clone(),
        ];
        self.observer
            .bind_slots(slots.into_iter().chain(extra), move |observer, args, input| {
                let Some((slots, rest)) = args.split_first_chunk::<6>() else {
                    return Err(js.error("TypeError", "Missing span registers"));
                };
                let [facts, span, receiver, end, start, started_at] = slots.clone();
                let extra: &[J::Value; N] = rest
                    .try_into()
                    .map_err(|_| js.error("TypeError", "Missing terminal registers"))?;
                let current = Self {
                    js,
                    observer,
                    kind,
                    facts,
                    span,
                    receiver,
                    end,
                    start,
                    started_at,
                };
                invoke(current, extra.clone(), input)
            })
    }
}
