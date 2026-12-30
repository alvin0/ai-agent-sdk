//! Pull order and activity through the SDK's standalone SSE reader.
use ai_agent_sdk::{Error, runtime::http::SseReader};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Case {
    chunks: VecDeque<Vec<u8>>,
    trace: Vec<Value>,
    stop: bool,
}

struct Body {
    trace: Rc<RefCell<Vec<Value>>>,
    chunks: VecDeque<Vec<u8>>,
    eof: bool,
}
impl Body {
    fn pull(&mut self) -> Option<Vec<u8>> {
        self.trace.borrow_mut().push(json!("pull"));
        let bytes = self.chunks.pop_front();
        self.eof = bytes.is_none();
        bytes
    }
}
impl Drop for Body {
    fn drop(&mut self) {
        if !self.eof {
            self.trace.borrow_mut().push(json!("cancel"));
        }
    }
}

#[tokio::test]
async fn pull_order_and_activity_match_parse_sse() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("sse_reader.json"))?;
    assert_eq!(cases.len(), 45);
    for case in cases {
        replay(case).await?;
    }
    Ok(())
}

async fn replay(case: Case) -> Test {
    let trace = Rc::new(RefCell::new(Vec::new()));
    let mut body = Body {
        trace: trace.clone(),
        chunks: case.chunks,
        eof: false,
    };
    let mut reader = SseReader::new(async move || Ok(body.pull())).on_activity(|| {
        trace.borrow_mut().push(json!("activity"));
        Ok(())
    });
    while let Some(event) = reader.next_event().await? {
        trace.borrow_mut().push(json!(event));
        if case.stop {
            break;
        }
    }
    drop(reader);
    assert_eq!(*trace.borrow(), case.trace);
    Ok(())
}

#[tokio::test]
async fn activity_error_and_event_limit_terminate_the_body() -> Test {
    let read = async || Ok(Some(b"data: A\n\ndata: B\n\n".to_vec()));
    let mut limited = SseReader::new(read).limits(1, 100);
    assert!(matches!(limited.next_event().await,Err(Error::Model{code,..}) if code=="HTTP_SSE_LIMIT_EXCEEDED"));
    assert!(limited.next_event().await?.is_none());
    let mut failed = SseReader::new(read).on_activity(|| Err(Error::model("ACTIVITY", "timer stopped")));
    assert!(matches!(failed.next_event().await,Err(Error::Model{code,..}) if code=="ACTIVITY"));
    assert!(failed.next_event().await?.is_none());
    Ok(())
}
