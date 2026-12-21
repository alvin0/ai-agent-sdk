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
            Request::Control(c) => match c.tool {
                _ if c.closed => return HostAction::Throw(Call::Throw { key: "closed" }),
                "memoryRead" | "memoryNote" if c.store => Call::call("store", vec![]),
                key if c.store && key.starts_with("board") => Call::call("store", vec![]),
                "taskCreate" | "taskUpdate" if c.board => {
                    Call::call("change", vec![c.member == 0, c.tool == "taskCreate"])
                }
                _ => Call::call("execute", vec![c.member == 0]),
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
