use super::{
    Fault, ManagedFault, MemberId, TeamRun, ToolOutcome, Value, WireFault, failure, invalid, read_arguments, rendered,
};
use crate::run_engine::session::managed_members::dependencies::PageFault;

fn parse(input: &Value) -> Result<(&str, u64), &'static str> {
    let input = input.as_object().ok_or("dependency name and offset required")?;
    let name = input.get("name").and_then(Value::as_str);
    let offset = match input.get("offset") {
        None | Some(Value::Null) => Some(0),
        Some(offset) => offset
            .as_f64()
            .filter(|number| number.fract() == 0.0 && (0.0..=9_007_199_254_740_991.0).contains(number))
            .map(offset_from_safe_integer),
    };
    name.zip(offset).ok_or("invalid dependency name or offset")
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "checked nonnegative safe integer"
)]
fn offset_from_safe_integer(number: f64) -> u64 {
    number as u64
}

pub(super) fn read(team: &TeamRun, member: MemberId, arguments: &str) -> Result<ToolOutcome, ManagedFault> {
    let input = match read_arguments(arguments) {
        Ok(value) => value,
        Err(error) => {
            return Ok(ToolOutcome {
                error: Some(error),
                ..ToolOutcome::default()
            });
        }
    };
    let page = match parse(&input) {
        Ok(input) => input,
        Err(error) => return Ok(invalid(error)),
    };
    let managed = team.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
    let page = super::super::coordinator::worker_id(member)
        .ok()
        .map_or(Err(PageFault::Uncommissioned), |id| managed.dependency_result(id, page));
    match page {
        Ok(page) => rendered(serde_json::to_value(page).map_err(WireFault::Output)?),
        Err(PageFault::Offset) => Ok(failure(
            "TOOL_FAILED",
            "offset must be a valid character boundary".into(),
        )),
        Err(PageFault::Uncommissioned) => Ok(failure(
            "TOOL_FAILED",
            "this worker was not commissioned against that dependency".into(),
        )),
    }
}
