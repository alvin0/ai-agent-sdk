//! Setting admission takes place before file access, prompts or network activity.
mod login_home;
use ai_agent_sdk::login::{CodexLogin, CopilotLogin, CopilotTokens, LoginError, LoginFile};
use serde::Deserialize;
type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Failure {
    code: Option<String>,
    message: String,
}
#[derive(Deserialize)]
struct Case {
    url: String,
    codex: Failure,
    device: Failure,
    api: Failure,
}

fn check<T>(actual: Result<T, LoginError>, expected: Failure) -> Test {
    let error = actual.err().ok_or("unsafe origin accepted")?;
    assert_eq!(error.code, expected.code.as_deref().unwrap_or("INVALID_REQUEST"));
    assert_eq!(error.message, expected.message);
    Ok(())
}

#[test]
fn bad_settings_match_typescript() -> Test {
    let home = login_home::Home::create()?;
    let path = home.0.join("unused.json");
    let cases: Vec<Case> = serde_json::from_str(include_str!("login_settings.json"))?;
    assert_eq!(cases.len(), 3);
    for case in cases {
        check(CodexLogin::new(LoginFile::at(&path)).issuer(&case.url), case.codex)?;
        check(CopilotLogin::new(LoginFile::at(&path)).issuer(&case.url), case.device)?;
        check(CopilotTokens::new(LoginFile::at(&path)).api_root(&case.url), case.api)?;
    }
    assert!(!path.exists());
    Ok(())
}
