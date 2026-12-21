//! Prompts shown to the model during a deep-mode self-check.

pub const ACCEPT: &str = concat!(
    "This self-check is accepted for the current run. Now deliver the answer or artifact requested by the",
    " current user or assigned task, preserving its requested content and format. For exact text, only ",
    "JSON, only a number, or another constrained format, return only the requested output. The summary ",
    "and evidence in this tool result are verification metadata; keep them out of the final answer unless",
    " the task requests them. If the task requests a report, provide the substantive findings or changes,",
    " supporting evidence or sources, and relevant limitations. Do not merely say the self-check passed ",
    "or refer to an earlier message. Do not call submit_result again in this run unless you perform new ",
    "substantive tool work that invalidates this submission. A later user request or worker follow-up ",
    "starts a new run and needs its own self-check.",
);

pub const ACCEPT_DRAFT: &str = concat!(
    "This self-check is accepted for the current run. You already gave the user a complete answer earlier",
    " in this run, before this check. If no user message or delegated task arrived after that answer and ",
    "it still satisfies every current requirement, reply with exactly <<deep-mode:answer-unchanged>> and ",
    "nothing else. If a user message or delegated task arrived after that answer, give the complete ",
    "answer to the latest request in full, even if the earlier answer seems correct. If this check found ",
    "something to correct or add, also give the complete corrected answer in full, as if the earlier one ",
    "did not exist: never summarize it, point back to it, or say the self-check passed. Do not call ",
    "submit_result again in this run unless you perform new substantive tool work that invalidates this ",
    "submission. A later user request or worker follow-up starts a new run and needs its own self-check.",
);

pub const ORPHAN: &str = concat!(
    "There is no earlier answer in this run eligible for <<deep-mode:answer-unchanged>> to keep. A new ",
    "user or delegated task after the earlier answer makes it ineligible too. Reply with the answer ",
    "itself now, in the requested format.",
);

pub const CHECK: &str = concat!(
    "Self-check required: this run has no accepted current self-check. Acceptance recorded in an earlier ",
    "run does not complete this request or follow-up; an earlier instruction not to resubmit applied only",
    " to that earlier run. Compare the current result against the user's objective and every constraint. ",
    "If anything is missing, continue with tools. If blocked and request_user_input is available, ask the",
    " user. Only when the work is actually complete, call submit_result. Keep verification in that tool ",
    "call and then deliver the current user or assigned task's requested output in its original format. ",
    "This reminder does not change the task or request a process report. Rephrasing a completion claim ",
    "without submitting does not satisfy this gate.",
);

pub const CHECK_INPUT: &str = concat!(
    "Your previously accepted submission is no longer current because a new user request or delegated ",
    "task arrived afterwards. Review the latest input and call submit_result again when complete; the old",
    " instruction not to resubmit no longer applies. Self-check required: this run has no accepted ",
    "current self-check. Acceptance recorded in an earlier run does not complete this request or follow-",
    "up; an earlier instruction not to resubmit applied only to that earlier run. Compare the current ",
    "result against the user's objective and every constraint. If anything is missing, continue with ",
    "tools. If blocked and request_user_input is available, ask the user. Only when the work is actually ",
    "complete, call submit_result. Keep verification in that tool call and then deliver the current user ",
    "or assigned task's requested output in its original format. This reminder does not change the task ",
    "or request a process report. Rephrasing a completion claim without submitting does not satisfy this ",
    "gate.",
);

pub const CHECK_TOOL: &str = concat!(
    "Your previously accepted submission is no longer current because you called another substantive tool",
    " afterwards. Review the later tool results and call submit_result again when complete; the old ",
    "instruction not to resubmit no longer applies. Self-check required: this run has no accepted current",
    " self-check. Acceptance recorded in an earlier run does not complete this request or follow-up; an ",
    "earlier instruction not to resubmit applied only to that earlier run. Compare the current result ",
    "against the user's objective and every constraint. If anything is missing, continue with tools. If ",
    "blocked and request_user_input is available, ask the user. Only when the work is actually complete, ",
    "call submit_result. Keep verification in that tool call and then deliver the current user or ",
    "assigned task's requested output in its original format. This reminder does not change the task or ",
    "request a process report. Rephrasing a completion claim without submitting does not satisfy this ",
    "gate.",
);
