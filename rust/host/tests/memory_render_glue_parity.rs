use ai_agent_sdk::core::memory::{MEMORY_RENDER_CLOSING, MEMORY_RENDER_PREAMBLE, MemoryRenderRows};
use serde::Deserialize;
use std::error::Error;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Recording {
    input: Vec<Item>,
    max_chars: f64,
    output: Vec<u16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    kind: String,
    content: String,
    created_at: String,
}

#[test]
fn replays_typescript_memory_render_in_utf16() -> Result<(), Box<dyn Error>> {
    let records: Vec<Recording> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/memory/memory-render-glue.json"
    ))?;
    for record in records {
        assert_eq!(render(record.max_chars, record.input)?, record.output);
    }
    Ok(())
}

fn render(max_chars: f64, mut items: Vec<Item>) -> Result<Vec<u16>, Box<dyn Error>> {
    items.sort_by(|left, right| left.created_at.cmp(&right.created_at));
    let mut layout = Vec::new();
    let mut content = Vec::new();
    let mut labels = Vec::new();
    for item in items {
        let kind = match item.kind.as_str() {
            "objective" => 0.0,
            "fact" => 3.0,
            "next-step" => 5.0,
            _ => return Err("unexpected fixture kind".into()),
        };
        let label = format!("- {} [{}]: ", item.kind, item.id);
        layout.extend([kind, label.encode_utf16().count() as f64]);
        labels.push(label);
        content.push(serde_json::to_string(&item.content)?.encode_utf16().collect::<Vec<_>>());
    }
    let delimiters = MEMORY_RENDER_PREAMBLE.len() + MEMORY_RENDER_CLOSING.len() + 2;
    let plan = MemoryRenderRows::from_layout(max_chars - delimiters as f64, &layout)?;
    let windows = plan.fit(|index| -> Result<u32, Box<dyn Error>> {
        Ok(u32::try_from(
            content.get(usize::try_from(index)?).ok_or("fixture row")?.len(),
        )?)
    })?;
    let mut rendered: Vec<_> = MEMORY_RENDER_PREAMBLE.encode_utf16().collect();
    for &[index, head, tail, kind] in windows.as_chunks::<4>().0 {
        let index = int(index)?;
        let text = content.get(index).ok_or("text")?;
        rendered.extend(std::iter::once(10).chain(labels.get(index).ok_or("label")?.encode_utf16()));
        rendered.extend(text.get(..int(head)?).ok_or("head width")?);
        if kind == 2.0 {
            rendered.push(0x2026);
            rendered.extend(text.get(text.len() - int(tail)?..).ok_or("tail width")?);
        }
    }
    rendered.extend(std::iter::once(10).chain(MEMORY_RENDER_CLOSING.encode_utf16()));
    Ok(rendered)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Validated u32 index"
)]
fn int(value: f64) -> Result<usize, Box<dyn Error>> {
    if (0.0..=f64::from(u32::MAX)).contains(&value) && value.fract() == 0.0 {
        Ok(usize::try_from(value as u32)?)
    } else {
        Err("invalid fixture index".into())
    }
}
