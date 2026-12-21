"""Temporarily install call-site counters, or restore the exact saved Rust sources."""
from pathlib import Path
import re
import shutil
import sys

backup = Path("target/perf/js-trait-sources")
core = Path("rust/core/src/js_glue.rs")
trait = core.with_name("js_glue") / "binding.rs"
native = Path("rust/native/src/js_glue.rs")
wasm = Path("rust/wasm/src/js_glue.rs")
sites = core.with_name("js_glue") / "diagnostic_sites.rs"
files = (core, trait, native, wasm)

methods = {
    "get": "get", "get_static": "get", "get_object_static": "get",
    "set": "set", "set_static": "set", "indexed": "get", "has": "has",
    "invoke": "call", "call": "call", "global_call": "call", "global_value": "get",
    "construct": "new_instance", "function": "function", "function5": "function",
    "scoped_function": "function", "observe_promise": "observe_promise",
}
helpers = {
    "call_static", "record", "record_static", "new_instance", "opt_get", "opt_call",
    "copy_defined", "copy_except", "error", "array", "stringify", "parse", "spread", "assign",
}


def location_counter(source, methods, helpers):
    # Array and callback signatures may contain semicolons inside their types.
    # A method declaration ends only at a semicolon at the end of the line.
    body = re.compile(r"(?m)^    fn (\w+)(\([^{}]*?\)[^{}]*?)(\{|;(?=[ \t]*$))")
    def inject(match):
        name = match[1]
        if name not in methods and name not in helpers:
            return match[0]
        tagged = "    #[track_caller]\n" + match[0]
        if name in methods and match[3] == "{":
            op = methods[name]
            tagged += f'\n        ai_agent_sdk_core::js_glue::count_diagnostic_site("{op}", 1);'
        return tagged
    return body.sub(inject, source)


if sys.argv[1:] == ["restore"]:
    for path in files:
        shutil.copyfile(backup / path, path)
    sites.unlink()
elif sys.argv[1:] == ["apply"]:
    if sites.exists():
        raise SystemExit("Counters are already installed")
    for path in files:
        saved = backup / path
        saved.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, saved)
    core.write_text(core.read_text() + """
mod diagnostic_sites;
pub use diagnostic_sites::{count_diagnostic_site, start_js_diagnostics, take_js_diagnostics};
""")
    sites.write_text("""
use std::{cell::RefCell, collections::BTreeMap, panic::Location};

type Counts = BTreeMap<(&'static str, &'static str), u64>;

thread_local! {
    static COUNTS: RefCell<Option<Counts>> = const { RefCell::new(None) };
}

#[track_caller]
pub fn count_diagnostic_site(operation: &'static str, count: u64) {
    let file = Location::caller().file();
    COUNTS.with_borrow_mut(|counts| {
        if let Some(counts) = counts {
            *counts.entry((file, operation)).or_default() += count;
        }
    });
}

pub fn start_js_diagnostics() {
    COUNTS.with_borrow_mut(|counts| *counts = Some(Counts::new()));
}

pub fn take_js_diagnostics() -> String {
    let counts = COUNTS.with_borrow_mut(Option::take).unwrap_or_default();
    let rows: Vec<_> = counts.into_iter().map(|((file, op), count)| (file, op, count)).collect();
    serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into())
}
""")
    trait.write_text(location_counter(trait.read_text(), {}, methods.keys() | helpers))
    for path, adapter in ((native, "Node"), (wasm, "Web")):
        source = path.read_text()
        start = source.index(f"impl Js for {adapter} {{")
        impl_text = source[start:]
        operations = methods.copy()
        if adapter == "Node":
            operations.pop("scoped_function")
        impl_text = location_counter(impl_text, operations, helpers)
        if adapter == "Node":
            impl_text = impl_text.replace(
                "        self.make_record(fields)",
                """        ai_agent_sdk_core::js_glue::count_diagnostic_site("set", u64::try_from(fields.len()).unwrap_or_default());
        self.make_record(fields)""",
            ).replace(
                "        self.copy_defined_properties(target, source, keys)",
                """        ai_agent_sdk_core::js_glue::count_diagnostic_site("copy_defined_field", u64::try_from(keys.len()).unwrap_or_default());
        self.copy_defined_properties(target, source, keys)""",
            )
        body = """
pub fn start_js_diagnostics() {
    ai_agent_sdk_core::js_glue::start_js_diagnostics();
}

pub fn take_js_diagnostics() -> String {
    ai_agent_sdk_core::js_glue::take_js_diagnostics()
}
"""
        if adapter == "Node":
            body = body.replace("\npub fn ", "\n#[napi_derive::napi]\npub fn ")
        else:
            for function, export in (
                ("start_js_diagnostics", "startJsDiagnostics"),
                ("take_js_diagnostics", "takeJsDiagnostics"),
            ):
                body = body.replace(f"pub fn {function}", f"#[wasm_bindgen(js_name = {export})]\npub fn {function}")
        path.write_text(source[:start] + impl_text + body)
else:
    raise SystemExit("Usage: js-trait-probes.py apply|restore")
