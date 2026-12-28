use super::{Call, Deep, Generation, SUBMIT};
use serde_json::json;

#[test]
fn an_exact_marker_can_prompt_for_text_after_a_draft_was_cleared() -> Result<(), &'static str> {
    let generation = Generation(1);
    let mut state = Deep::default();
    let submission = json!({"summary": "Verified.", "evidence": []});
    state.admitted_submission(submission, true, generation)?;
    state.finish_step(true, generation);

    let facts = super::StopFacts {
        yielded: false,
        continued: false,
        completed: true,
        can_continue: true,
        marker_reply: true,
        left: false,
    };
    assert!(matches!(state.next("", generation, facts), Some(super::Prompt::Orphan)));
    assert!(
        state
            .next(
                "",
                generation,
                super::StopFacts {
                    yielded: false,
                    continued: false,
                    completed: true,
                    can_continue: true,
                    marker_reply: true,
                    left: false,
                }
            )
            .is_none()
    );
    Ok(())
}

#[test]
fn substantive_siblings_and_new_input_invalidate_self_check() -> Result<(), &'static str> {
    let mut state = Deep::default();
    let answer = json!({ "summary": "Verified.", "evidence": ["Result"] });
    let submit = Call {
        name: SUBMIT,
        completion_exempt: true,
    };
    let run = Call {
        name: "work",
        completion_exempt: false,
    };
    for siblings in [[submit, run], [submit, submit]] {
        let result = state.submission(answer.clone(), &siblings, Generation(1))?;
        assert_eq!(result.get("accepted").and_then(serde_json::Value::as_bool), Some(false));
        state.finish_step(true, Generation(1));
        assert!(state.completion().is_none());
    }
    let result = state.submission(answer, &[submit], Generation(2))?;
    assert_eq!(result.get("accepted").and_then(serde_json::Value::as_bool), Some(true));
    state.finish_step(true, Generation(2));
    assert!(state.completion().is_some());
    state.steering(Generation(3));
    assert!(state.completion().is_none());
    Ok(())
}

#[test]
fn a_submission_from_before_steering_cannot_confirm_the_new_objective() -> Result<(), &'static str> {
    let mut state = Deep::default();
    state.admitted_submission(json!({"summary":"Verified","evidence":[]}), true, Generation(1))?;
    state.steering(Generation(2));
    state.finish_step(true, Generation(2));
    assert!(state.completion().is_none());
    assert!(
        state
            .prompt(super::Prompt::NoDraft)
            .contains("previously accepted submission")
    );
    Ok(())
}
