use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_mode::{DeepModeDecision, Fact, answer::marker, completion_eligible, deep_mode_decision},
        io::{AbortSignal, Host, Value},
        mode,
    },
};
use serde_json::json;
use std::{cell::Cell, error::Error, rc::Rc};

const MARKER: &str = "<<deep-mode:answer-unchanged>>";

struct HookFacts {
    checked: bool,
    exact: bool,
    has_draft: bool,
    has_text: bool,
    nudged: bool,
}

impl HookFacts {
    fn observe(&self, fact: Fact, attempts: &mut i32) -> f64 {
        if fact == Fact::IncrementAnswers {
            *attempts += 1;
            return f64::from(*attempts);
        }
        let value = match fact {
            Fact::Completed | Fact::CanContinue => true,
            Fact::HasCompletion | Fact::MarkerReply => self.checked,
            Fact::HasDraft => self.has_draft,
            Fact::AlreadyNudged => self.nudged,
            Fact::MarkerText => self.exact,
            Fact::HasText => self.has_text,
            _ => false,
        };
        f64::from(u8::from(value))
    }
}

#[tokio::test(flavor = "current_thread")]
async fn replays_marker_only_agent_run() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/deep-mode/run-agent.json"))?;
    let host = TokioHost::new()?.with_callback("stream", async |_, _| {
        let (first, second) = MARKER.split_at(12);
        Ok(json!([first, second]))
    });
    let stream = host.call("stream", Value::Null, &AbortSignal::default()).await?;
    let chunks: Vec<String> = serde_json::from_value(stream)?;
    let mut held = Vec::new();
    for chunk in chunks {
        held.extend(chunk.encode_utf16());
        assert!(marker::check(&held, 3));
    }
    assert!(marker::check(&held, 1));
    let stripped = marker::project(&held, 1);
    let text = String::from_utf16(stripped.get(1..).ok_or("missing projected text")?)?;
    let completed = completion_eligible(true, |fact| {
        Ok::<_, std::convert::Infallible>(match fact {
            Fact::Completed => 1.0,
            Fact::HasText => f64::from(u8::from(!text.is_empty())),
            _ => 0.0,
        })
    })?;
    assert_eq!(
        fixture,
        json!([
            {"type": "agent-start", "mode": "basic", "maxTurns": 1},
            {"type": "turn-end", "text": text},
            {"type": "agent-end", "text": text, "completed": completed},
        ])
    );
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_deep_mode_end_hook() -> Result<(), Box<dyn Error>> {
    let fixture: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/deep-mode/end-hook.json"))?;
    let prompts = Rc::new(Cell::new(0));
    let recorded = Rc::clone(&prompts);
    let host = TokioHost::new()?.with_callback("prompt", async move |input, _| {
        assert!(input.as_str().is_some_and(|text| !text.is_empty()));
        recorded.set(recorded.get() + 1);
        Ok(Value::Null)
    });
    let (mut attempts, mut draft, mut nudged) = (0, None, false);
    let mut actual = Vec::new();
    for case in &fixture {
        let checked = case.get("checked").and_then(Value::as_bool).ok_or("missing checked")?;
        let text = case.get("text").and_then(Value::as_str).ok_or("missing text")?;
        let exact = marker::check(&text.encode_utf16().collect::<Vec<_>>(), 1);
        if checked {
            draft = None;
        }
        let facts = HookFacts {
            checked,
            exact,
            has_draft: draft.is_some(),
            has_text: !text.is_empty(),
            nudged,
        };
        let mode = deep_mode_decision(
            |fact| Ok::<_, std::convert::Infallible>(facts.observe(fact, &mut attempts)),
            3.0,
        )?;
        let prompt = match mode {
            DeepModeDecision::PromptWithDraft => {
                draft = Some(text);
                Some("check")
            }
            DeepModeDecision::NudgeOrphan => {
                nudged = true;
                Some("orphan")
            }
            _ => None,
        };
        if let Some(prompt) = prompt {
            let instruction = mode::policy("modeControlText", &json!(prompt))?;
            host.call("prompt", instruction, &AbortSignal::default()).await?;
        }
        actual.push(
            json!({"checked": checked, "text": text, "draft": draft, "attempts": attempts,
            "nudged": nudged, "prompts": prompts.get()}),
        );
    }
    assert_eq!(actual, fixture);
    Ok(())
}
