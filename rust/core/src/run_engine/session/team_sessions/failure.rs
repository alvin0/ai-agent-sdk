//! Encode a failed member command without dropping unrelated publications.
use super::{MemberId, WireFault};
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
