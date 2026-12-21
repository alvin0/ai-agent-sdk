//! Fixed turn publication fields. Engine admission reads live facts at run time.
pub(super) fn profiles() -> &'static str {
    concat!(
        r#"{"inlineSurface":"agent-inline","instructionSource":"agent-system","emptySystem":"","#,
        r#""publish":true,"retainMessages":true,"stopOnFinish":[true,false],"#,
        r#""errors":{"binding":"Missing detached tool continuation binding","#,
        r#""stopped":"turn event consumer stopped"}}"#,
    )
}
