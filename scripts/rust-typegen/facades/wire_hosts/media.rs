//! Ordered media capture. The final variant is the fallback and must not
//! trigger one extra source.kind read. A2A reuses the observed media type.
use super::Module;
struct Source {
    kind: &'static str,
    fields: &'static [&'static str],
}
const URL: Source = Source {
    kind: "url",
    fields: &["url"],
};
const INLINE: Source = Source {
    kind: "base64",
    fields: &["mediaType", "data"],
};
struct Image {
    sources: &'static [Source],
    detail: bool,
    echo_media: bool,
}
const CHAT: Image = Image {
    sources: &[
        Source {
            kind: "file",
            fields: &[],
        },
        URL,
        INLINE,
    ],
    detail: true,
    echo_media: false,
};
const LINK: Image = Image {
    sources: &[
        URL,
        INLINE,
        Source {
            kind: "file",
            fields: &["fileId"],
        },
    ],
    detail: false,
    echo_media: true,
};

fn emit(m: &mut Module, image: &Image) {
    m.import("import type", &["ContentBlock"], "@alvin0/ai-agent-sdk-core");
    let parameter = if image.detail { ", type: string" } else { "" };
    let tag = if image.detail { "type" } else { "type: 'image'" };
    m.line(&format!(
        "export function captureImage(block: Extract<ContentBlock, {{type: 'image'}}>{parameter}) {{"
    ));
    for (index, source) in image.sources.iter().enumerate() {
        let branch = index + 1 < image.sources.len();
        let pad = if branch { "    " } else { "  " };
        if branch {
            m.line(&format!("  if (block.source.kind === '{}') {{", source.kind));
        }
        let mut fields = vec![format!("kind: '{}'", source.kind)];
        for key in source.fields {
            m.line(&format!("{pad}const {key} = block.source.{key}"));
            fields.push((*key).into());
        }
        if image.echo_media && source.fields.contains(&"mediaType") {
            fields.push("urlMediaType: mediaType".into());
        }
        let detail = if image.detail && !source.fields.is_empty() {
            ", detail: block.detail"
        } else {
            ""
        };
        m.line(&format!(
            "{pad}return {{ {tag}, source: {{ {} }}{detail} }}",
            fields.join(", ")
        ));
        if branch {
            m.line("  }");
        }
    }
    m.line("}");
}
pub(super) fn chat(m: &mut Module) {
    emit(m, &CHAT)
}
pub(super) fn link(m: &mut Module) {
    emit(m, &LINK)
}
