use super::super::{Module, Type};

pub(super) struct OptionalUtf16Result {
    pub(super) name: &'static str,
    pub(super) accessor: &'static str,
    pub(super) native: &'static str,
    pub(super) words: &'static str,
    pub(super) encode: &'static str,
    pub(super) decode: &'static str,
}

impl OptionalUtf16Result {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            accessor,
            native,
            words,
            encode,
            decode,
        } = self;
        module.line(&format!("export function {name}(value: string): string {{"));
        module.line(&format!("  const runtime = {accessor}()"));
        module.line(&format!(
            "  if (runtime.{native} !== undefined) return runtime.{native}(value) ?? value"
        ));
        module.line(&format!("  const result = runtime.{words}!({encode}(value))"));
        module.line(&format!("  return result.length === 0 ? value : {decode}(result)"));
        module.line("}");
    }
}

pub(super) fn identity_cache(module: &mut Module, name: &str, cache: (&str, Type), serializer: (&str, &str)) {
    let (key, value) = cache;
    let (state, reference) = serializer;
    let ty = value.render(&mut module.counts, 0, 0);
    module.line(&format!("const {name} = {{ {key}: new {ty}(), {state}: {reference} }}"));
}

pub(super) fn bounded_integer(module: &mut Module, name: &str, value: usize) {
    let value = value.to_string();
    module.line(&format!("export const {name} = {value}"));
}
