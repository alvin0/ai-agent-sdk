use crate::facades::{Docs, Module, Signature, docs, quote};

/// Preserve omitted and non-finite numeric options across a JSON boundary.
pub(super) struct NumericOptionCall {
    pub(super) name: &'static str,
    pub(super) entry: &'static str,
    pub(super) operation: &'static str,
    pub(super) value: &'static str,
    pub(super) options: &'static str,
    pub(super) property: &'static str,
    pub(super) range_error: &'static str,
    pub(super) signature: Signature,
    pub(super) comments: Docs,
}

impl NumericOptionCall {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            entry,
            operation,
            value,
            options,
            property,
            range_error,
            signature,
            comments,
        } = self;
        let signature = signature.render(module);
        let fact = format!("{options}.{property}");
        module.line(docs(comments, 0).trim_end());
        module.line(&format!("export function {name}{signature} {{"));
        module.line("  try {");
        module.line(&format!(
            "    return {entry}({}, {value}, {{ ...{options},",
            quote(operation)
        ));
        module.line(&format!(
            "      {property}: {fact} == null ? undefined : (Number.isFinite({fact}) ? {fact} : false),"
        ));
        module.line("    })");
        module.line("  } catch (error) {");
        module.line(&format!(
            "    if (error instanceof Error && error.message === {}) {{",
            quote(range_error)
        ));
        module.line("      throw new RangeError(error.message)");
        module.line("    }");
        module.line("    throw error");
        module.line("  }");
        module.line("}");
    }
}

pub(super) struct CapturedScalar {
    pub(super) entry: &'static str,
    pub(super) capture: &'static str,
    pub(super) name: &'static str,
    pub(super) param: &'static str,
    pub(super) input: &'static str,
    pub(super) result: &'static str,
    pub(super) predicate: bool,
    pub(super) comments: Docs,
}

impl CapturedScalar {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            entry,
            capture,
            name,
            param,
            input,
            result,
            predicate,
            comments,
        } = self;
        let output = if predicate {
            format!("{param} is {result}")
        } else {
            result.to_owned()
        };
        module.line(docs(comments, 0).trim_end());
        module.line(&format!("export function {name}({param}: {input}): {output} {{"));
        module.line(&format!("  return {entry}({}, {capture}({param}))", quote(name)));
        module.line("}");
        module.line("");
    }
}

/// Retain the original host value when Rust selects one of two arguments.
pub(super) struct NullableSelection {
    pub(super) name: &'static str,
    pub(super) entry: &'static str,
    pub(super) operation: &'static str,
    pub(super) first: (&'static str, &'static str),
    pub(super) optional: (&'static str, &'static str),
    pub(super) result: &'static str,
    pub(super) comments: Docs,
}

impl NullableSelection {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            entry,
            operation,
            first,
            optional,
            result,
            comments,
        } = self;
        let (first, capture_first) = first;
        let (optional, capture_optional) = optional;
        module.line(docs(comments, 0).trim_end());
        module.line(&format!(
            "export function {name}({first}: {result}, {optional}: {result} | undefined): {result} {{"
        ));
        module.line(&format!(
            "  const useOptional = {entry}<boolean>({}, {capture_first}({first}),",
            quote(operation),
        ));
        module.line(&format!(
            "    ...({optional} === undefined ? [] : [{capture_optional}({optional})]))"
        ));
        module.line(&format!("  return useOptional ? {optional} as {result} : {first}"));
        module.line("}");
    }
}
