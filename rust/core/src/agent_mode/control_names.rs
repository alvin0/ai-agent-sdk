pub const COMPLETE: &str = "submit_result";
pub const REQUEST_USER_INPUT: &str = "request_user_input";
/// In deep mode this exact reply keeps the previously verified answer. Basic mode treats it as text.
pub const UNCHANGED_ANSWER_MARKER: &str = "<<deep-mode:answer-unchanged>>";

pub fn is_top_level_control(name: &str) -> bool {
    name == COMPLETE
}

pub fn is_mode_control(name: &str) -> bool {
    is_top_level_control(name) || name == REQUEST_USER_INPUT
}
