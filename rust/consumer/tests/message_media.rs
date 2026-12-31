//! Projections must traverse provider and tool outputs on just the request copy.
use ai_agent_sdk::{
    Agent, Chunk, ContentBlock, Document, Error, Finish, History, HistoryWrite, Image, InputModality, InputPolicy,
    Message, Model, ModelRequest, ModelStream, ToolResult, model_stream, run_agent,
};
use serde_json::{Value, json};

type Test = Result<(), Box<dyn std::error::Error>>;

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct TextOnly(Arc<AtomicUsize>);
impl Model for TextOnly {
    fn input_modalities(&self, _: &str) -> Option<&[InputModality]> {
        Some(&[InputModality::Text])
    }
    fn stream(&self, request: ModelRequest) -> ModelStream {
        self.0.fetch_add(1, Ordering::Relaxed);
        let prompt = serde_json::to_string(&request.messages.iter().map(|m| &m.content).collect::<Vec<_>>());
        ModelStream::new(model_stream([
            Chunk::text_end(0, prompt.unwrap_or_default()),
            Chunk::Finish(Finish::Stop),
        ]))
    }
}

fn journal() -> Result<History, Error> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("q", "read"))?;
    let call = ContentBlock::tool_call("id", "lookup", json!({}));
    history.append(HistoryWrite::assistant(Message::assistant(
        "a",
        "p",
        "gpt-6-luna",
        [call],
    )))?;
    history.append(HistoryWrite::tool_call("id", "lookup", "{}"))?;
    let result = ToolResult::success(1)?.with_content([
        ContentBlock::from(Image::base64("image/png", "YQ==")),
        ContentBlock::from(Document::file("doc")),
    ]);
    history.append(HistoryWrite::tool_result("r", "id", "lookup", result)?)?;
    Ok(history)
}

async fn project(image: InputPolicy, document: InputPolicy) -> Result<Value, Box<dyn std::error::Error>> {
    let calls = Arc::new(AtomicUsize::new(0));
    let session = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .build()?
        .session()
        .model_provider("p", TextOnly(calls.clone()));
    let mut direct = run_agent(session, journal()?)?;
    let answer = direct
        .stream()
        .with_image_policy(image)?
        .with_document_policy(document)?
        .finish()
        .await;
    let count = calls.load(Ordering::Relaxed);
    let result = match answer {
        Ok(answer) => {
            let prompt: Vec<Vec<ContentBlock>> = serde_json::from_str(&answer.text)?;
            let tool = prompt
                .iter()
                .flatten()
                .find(|block| block.kind == "tool-result")
                .ok_or("prompt")?;
            json!({"calls":count,"content":tool.fields.get("content")})
        }
        Err(Error::Model { code, .. }) => json!({"calls":count,"code":code}),
        Err(other) => return Err(other.into()),
    };
    let history = direct.into_history();
    let saved = history
        .messages()
        .find(|message| message.content.iter().any(|b| b.kind == "tool-result"));
    assert!(serde_json::to_string(&saved.ok_or("missing tool result")?.content)?.contains("YQ=="));
    Ok(result)
}

#[tokio::test]
async fn text_model_projects_nested_tool_payloads_only_on_its_request() -> Test {
    use InputPolicy::{Project, Strict};
    let evidence: Value = serde_json::from_str(include_str!("message_media.json"))?;
    let rows = [
        project(Strict, Project).await?,
        project(Project, Strict).await?,
        project(Project, Project).await?,
    ];
    assert_eq!(Some(json!(rows)), evidence.get("policies").cloned());
    Ok(())
}
use ai_agent_sdk::{
    content_has_document, content_has_image, project_documents_for_text_model, project_images_for_text_model,
    text_only_document_text, text_only_image_text,
};
use serde::Deserialize;
use std::borrow::Cow;

#[derive(Deserialize)]
struct Sample {
    input: Vec<Vec<ContentBlock>>,
    has: Vec<bool>,
    projected: Value,
    remains: Vec<bool>,
    texts: Vec<String>,
}

impl Sample {
    fn check(
        self,
        has: fn(&[ContentBlock]) -> bool,
        project: fn(&[Message]) -> Cow<'_, [Message]>,
        texts: Vec<String>,
    ) -> Test {
        assert_eq!(self.texts, texts);
        let original: Vec<_> = self
            .input
            .into_iter()
            .map(|content| Message {
                role: "user".into(),
                content,
                extra: Default::default(),
            })
            .collect();
        let flags = |messages: &[Message]| messages.iter().map(|row| has(&row.content)).collect::<Vec<_>>();
        let actual = project(&original);
        assert!(matches!(actual, Cow::Owned(_)));
        assert_eq!(flags(&original), self.has);
        assert_eq!(flags(&actual), self.remains);
        let output = actual.iter().map(|m| &m.content).collect::<Vec<_>>();
        assert_eq!(serde_json::to_value(output)?, self.projected);
        assert!(matches!(project(&actual), Cow::Borrowed(_)));
        Ok(())
    }
}

#[test]
fn standalone_inspection_and_placeholders_follow_the_recorded_sources() -> Test {
    #[derive(Deserialize)]
    struct Cases {
        image: Sample,
        document: Sample,
    }
    let cases: Cases = serde_json::from_str(include_str!("message_media.json"))?;
    let images = [
        Image::base64("image/png", "YQ=="),
        Image::url("https://example.invalid/🙂.gif"),
        Image::file(""),
    ];
    let mut empty = Document::file("ignored");
    empty.filename = Some(String::new());
    let mut named = Document::url("x");
    named.filename = Some("résumé.pdf".into());
    let documents = [
        Document::pdf("Yg=="),
        Document::url("https://example.invalid/🙂.pdf"),
        Document::file("doc"),
        empty,
        named,
    ];
    assert_eq!(
        images.each_ref().map(|image| image.source.kind()),
        ["base64", "url", "file"]
    );
    assert_eq!(
        documents.each_ref().map(|doc| doc.source.kind()),
        ["base64", "url", "file", "file", "url"]
    );
    assert_eq!(Document::pdf("Yg==").source.media_type(), Some("application/pdf"));
    cases.image.check(
        content_has_image,
        project_images_for_text_model,
        images.iter().map(text_only_image_text).collect(),
    )?;
    cases.document.check(
        content_has_document,
        project_documents_for_text_model,
        documents.iter().map(text_only_document_text).collect(),
    )
}

#[test]
fn direct_model_request_applies_policies_and_retains_shared_messages() -> Test {
    use InputPolicy::{Project, Strict};
    use ai_agent_sdk::ImageMediaType;
    let image = Image::base64(ImageMediaType::Png, "YQ==");
    let msg = Arc::new(Message {
        role: "user".into(),
        content: vec![image.into()],
        extra: Default::default(),
    });
    let mut request = ModelRequest::new("p", "gpt-6-luna");
    request.messages = vec![msg.clone()].into();
    request.project_for_modalities(&[InputModality::Image], Strict, Project)?;
    assert!(request.messages.first().is_some_and(|row| Arc::ptr_eq(row, &msg)));
    let model = TextOnly(Arc::new(AtomicUsize::new(0)));
    assert!(
        matches!(request.project_input(&model,Strict,Project),Err(Error::Model{code,..}) if code=="UNSUPPORTED_IMAGE_INPUT")
    );
    request.project_input(&model, Project, Project)?;
    let first = request.messages.first().ok_or("missing message")?;
    assert!(!content_has_image(&first.content));
    assert!(content_has_image(&msg.content));
    Ok(())
}
