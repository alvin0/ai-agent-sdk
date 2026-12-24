//! Ordered media capture. The branches only choose which fields to read. The
//! kind of the last read goes to Rust as it is, and Rust picks the fallback.
//! No extra source.kind read happens. A2A reuses the observed media type.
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
    let parameter = if image.detail { ", type: string" } else { "" };
    let tag = if image.detail { "type" } else { "type: 'image'" };
    let mut keys = Vec::new();
    for key in image.sources.iter().flat_map(|source| source.fields) {
        keys.push(format!("readonly {key}?: unknown"));
    }
    m.line(&format!(
        "type Source = {{ readonly kind: unknown; {} }}",
        keys.join("; ")
    ));
    let detail = if image.detail {
        "; readonly detail?: unknown"
    } else {
        ""
    };
    m.line(&format!(
        "export function captureImage(block: {{ readonly source: Source{detail} }}{parameter}) {{"
    ));
    let last = image.sources.len().saturating_sub(2);
    for (index, source) in image.sources.iter().enumerate() {
        let branch = index + 1 < image.sources.len();
        let pad = if branch { "    " } else { "  " };
        if index == last {
            m.line("  const kind = block.source.kind");
        }
        if branch {
            let read = if index == last { "kind" } else { "block.source.kind" };
            m.line(&format!("  if ({read} === '{}') {{", source.kind));
        }
        let mut fields = vec![if index < last {
            format!("kind: '{}'", source.kind)
        } else {
            "kind".to_owned()
        }];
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
