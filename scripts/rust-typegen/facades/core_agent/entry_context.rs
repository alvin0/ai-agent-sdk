use super::super::Module;

pub(super) fn context_index(module: &mut Module) {
    ts_link!(module, type_export [
        [ContextSection], [ContextSectionResolveInput], [ContextSectionScope], [ContextSectionState], [ContextToolTouch]
    ] from "./types.ts");
    ts_link!(module, mixed_export [
        [CONTEXT_SECTION_ID_PATTERN], [CONTEXT_SECTION_INVALID], [CONTEXT_SECTION_PRODUCER_PREFIX],
       [ContextSectionRuntime], [MAX_CONTEXT_SECTION_TEXT_BYTES], [captureContextSections], [defineContextSection]
    ] from "./section.ts");
}
