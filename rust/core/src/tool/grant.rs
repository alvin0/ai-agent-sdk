//! Portable limits and identifiers for an agent's program grants.

use super::definition::positive_safe_integer;
use std::fmt::Write;

pub mod access;

pub const MAX_GRANTS: u32 = 16;

pub fn valid_call_limit(value: f64, maximum: f64) -> bool {
    positive_safe_integer(value) && value <= maximum
}

pub fn valid_exposure(value: &str) -> bool {
    access::ProgramExposure::parse(value).is_some()
}

pub fn section_id(codepoints: impl IntoIterator<Item = u32>) -> String {
    let mut id = String::from("program:");
    for (index, point) in codepoints.into_iter().enumerate() {
        if index != 0 {
            id.push('-');
        }
        let _ = write!(id, "{point:x}");
    }
    id
}

/// A session can intersect the agent's grant and reduce its call cap or exposure.
pub fn code_mode_access(outside_allow: bool, calls: Option<f64>, cap: Option<f64>, widens_exposure: bool) -> bool {
    !outside_allow && !calls.zip(cap).is_some_and(|(calls, cap)| calls > cap) && !widens_exposure
}

/// Indexed names retain JS code-unit identity (including unmatched surrogates).
/// The first failure determines the error and the two operand slots.
#[derive(serde::Deserialize)]
struct GrantRow(u32, Vec<u32>, Option<f64>, u8);

pub(crate) mod snapshot;

enum GrantFault {
    Data(&'static str),
    Packet,
    Name,
    Reserved(u32),
    Duplicate(u32),
    Control,
    Calls(u32),
    Exposure(u32),
    Nested(u32, u32),
}

fn validate(packet: &str) -> Result<(), GrantFault> {
    let Ok(rows) = serde_json::from_str::<Vec<GrantRow>>(packet) else {
        return Err(GrantFault::Packet);
    };
    let mut admission = Admission::default();
    for GrantRow(name, allow, calls, exposure) in &rows {
        admission.register(*name)?;
        validate_options(*name, allow, *calls, *exposure)?;
    }
    admission.finish(&rows)
}

/// Grant names are checked in input order. Forward references are checked
/// only once the entire set of program names is known.
#[derive(Default)]
struct Admission(std::collections::HashSet<u32>);

impl Admission {
    fn register(&mut self, name: u32) -> Result<(), GrantFault> {
        match name {
            0 => Err(GrantFault::Name),
            1 | 2 => Err(GrantFault::Reserved(name)),
            _ if !self.0.insert(name) => Err(GrantFault::Duplicate(name)),
            _ => Ok(()),
        }
    }

    fn finish(self, rows: &[GrantRow]) -> Result<(), GrantFault> {
        for GrantRow(name, allow, _, _) in rows {
            if let Some(child) = allow.iter().find(|child| self.0.contains(*child)) {
                return Err(GrantFault::Nested(*name, *child));
            }
        }
        Ok(())
    }
}

fn validate_options(name: u32, allow: &[u32], calls: Option<f64>, exposure: u8) -> Result<(), GrantFault> {
    if allow.contains(&1) {
        return Err(GrantFault::Control);
    }
    if !calls.is_some_and(|n| valid_call_limit(n, f64::from(crate::agent_loop::program_constants::MAX_PROGRAM_CALLS))) {
        return Err(GrantFault::Calls(name));
    }
    if exposure > 2 {
        return Err(GrantFault::Exposure(name));
    }
    Ok(())
}

/// Keep the portable diagnostic codes for existing Cargo callers.
pub fn admit_programs(packet: &str) -> String {
    match validate(packet) {
        Ok(()) => String::new(),
        Err(GrantFault::Data(message)) => message.into(),
        Err(GrantFault::Packet) => "Invalid program grant packet".into(),
        Err(GrantFault::Name) => "program grant tool must be a non-empty string".into(),
        Err(GrantFault::Reserved(name)) => format!("reserved:{name}"),
        Err(GrantFault::Duplicate(name)) => format!("duplicate:{name}"),
        Err(GrantFault::Control) => "control".into(),
        Err(GrantFault::Calls(name)) => format!("calls:{name}"),
        Err(GrantFault::Exposure(name)) => format!("exposure:{name}"),
        Err(GrantFault::Nested(name, child)) => format!("nested:{name}:{child}"),
    }
}

/// Atomically admit a captured turn or grant graph.
pub fn host_admission(packet: &str) -> String {
    snapshot::admit(packet)
}

#[cfg(test)]
mod tests {
    use super::admit_programs;

    #[test]
    fn detects_forward_references_after_admitting_the_whole_batch() {
        assert_eq!(admit_programs("[[3,[4],1,0],[4,[],2,1]]"), "nested:3:4");
        assert_eq!(admit_programs("[[3,[4],1,0],[4,[],0,1]]"), "calls:4");
        assert_eq!(admit_programs("[[3,[4],1,0]]"), "");
    }
}
