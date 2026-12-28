//! Parse model controls before entering the application tool pipeline.
use super::{SendInput, Tool, ToolOutcome, compatibility, invalid, read_arguments, unread, wait_input};
use crate::run_engine::session::{managed_request::SpawnRequest, team_sessions::batch_input::SpawnBatch};
use crate::team::managed_catalog::Surface;

pub(in crate::run_engine) fn validate_control(tool: Tool, raw: &str) -> Option<ToolOutcome> {
    let input = match read_arguments(raw) {
        Err(error) => return Some(unread(error)),
        Ok(input) => input,
    };
    let result = match tool {
        Tool::Send => SendInput::parse(&input, "", true).map(drop),
        Tool::Spawn => SpawnRequest::model(input).map(drop),
        Tool::SpawnBatch => SpawnBatch::parse(input, u16::MAX)
            .map(drop)
            .map_err(|error| error.message()),
        Tool::Wait => wait_input::Input::parse(&input, input.get("names").is_some())
            .map(drop)
            .map_err(|error| error.message().to_owned()),
        Tool::Close => {
            let surface = if input.get("name").is_some() {
                Surface::Legacy
            } else {
                Surface::Lean
            };
            compatibility::close_input(&input, surface).map(drop)
        }
        _ => return None,
    };
    result.err().map(|message| invalid(&message))
}
