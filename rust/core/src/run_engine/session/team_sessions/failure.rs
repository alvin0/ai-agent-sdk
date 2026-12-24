//! Encode a failed member command without dropping unrelated publications.
use super::{JsonSession, MemberId, WireFault};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BindingFailure {
    code: FailureCode,
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum FailureCode {
    InvalidInput,
    InvalidState,
}

fn append_packet(output: &mut String, member: MemberId, publication: &impl Serialize) -> Result<(), WireFault> {
    let encoded = serde_json::to_string(&(member, publication)).map_err(WireFault::Output)?;
    output.push_str(&encoded);
    Ok(())
}

/// Refuse the command of one member. The host then ends the run of that member
/// alone, and the run reports why.
pub(super) fn refuse(
    output: &mut String,
    (member, session): (MemberId, &mut JsonSession),
    error: WireFault,
) -> Result<(), WireFault> {
    if let Some(active) = &mut session.active {
        active.refuse(&error);
    }
    append_failure(output, member, error)
}

pub(super) fn append_failure(output: &mut String, member: MemberId, error: WireFault) -> Result<(), WireFault> {
    let code = match error {
        WireFault::Input(_) => FailureCode::InvalidInput,
        WireFault::Run(_) => FailureCode::InvalidState,
        WireFault::Output(_) => return Err(error),
    };
    append_packet(
        output,
        member,
        &BindingFailure {
            code,
            message: error.to_string(),
        },
    )
}
