//! Bind a single live team capability. Only coordinator data enters the tuple.
use super::{Control, Fault, Value, decode, json, policy};
use crate::run_engine::host_executor::{HostAction, HostOperation, WireAction};
enum Request<'a> {
    Member([bool; 2]),
    Quiet([bool; 2]),
    Control(Control<'a>),
}
struct Managed<'a>(Request<'a>);
type Call = WireAction<&'static str, Vec<bool>>;
impl HostOperation for Managed<'_> {
    type Receipt = ();
    type Effect = Call;
    type Output = ();
    type Error = Call;
    fn resume(&mut self, (): ()) -> HostAction<Call, (), Call> {
        let action = match &self.0 {
            Request::Member(facts) => Call::call(policy::member_route(*facts), vec![]),
            Request::Quiet(facts) => Call::call(
                match facts {
                    [true, _] => "dispose",
                    [_, true] => "mail",
                    _ => "begin",
                },
                vec![],
            ),
            Request::Control(c) => match route(c.tool, [c.closed, c.store, c.board]) {
                Route::Closed => return HostAction::Throw(Call::Throw { key: "closed" }),
                Route::Store => Call::call("store", vec![]),
                Route::Change => Call::call("change", vec![c.member == 0, c.tool == "taskCreate"]),
                Route::Execute => Call::call("execute", vec![c.member == 0]),
            },
        };
        HostAction::Effect(action)
    }
}
pub(super) fn dispatch(operation: &str, input: &Value) -> Result<Value, Fault> {
    let request = match operation {
        "teamPortMember" => Request::Member(decode(input)?),
        "teamPortQuiet" => Request::Quiet(decode(input)?),
        _ => Request::Control(decode(input)?),
    };
    Ok(match Managed(request).resume(()) {
        HostAction::Effect(action) | HostAction::Throw(action) => json!(action),
        HostAction::Finish(()) => Value::Null,
    })
}

#[derive(PartialEq, Eq)]
pub(crate) enum Route {
    Closed,
    Store,
    Change,
    Execute,
}
pub(crate) fn route(tool: &str, [closed, store, board]: [bool; 3]) -> Route {
    match tool {
        _ if closed => Route::Closed,
        "memoryRead" | "memoryNote" if store => Route::Store,
        key if store && key.starts_with("board") => Route::Store,
        "taskCreate" | "taskUpdate" if board => Route::Change,
        _ => Route::Execute,
    }
}
