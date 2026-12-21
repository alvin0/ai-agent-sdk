use super::super::forward::ResultView;
use super::super::projection::{ControlledArray, Field, TreeProjection};
use super::{array, emit as forward};
use crate::facades::{
    Binding::{Type, Value},
    Module, Parameter, Signature, applied, link, named,
};

pub(in crate::facades::companions) fn emit(module: &mut Module) {
    let types = &[Type("ExecCapability"), Type("ExecClassification"), Type("ExecOutcome")];
    link(module, false, &[Value("call")], "./internal/call.ts");
    link(module, false, &[Value("DEFAULT_EXEC_OUTCOMES")], "./exec-types.ts");
    link(module, false, types, "./exec-types.ts");
    link(
        module,
        true,
        &[Value("splitCommands"), Value("tokenizeScript")],
        "./exec-shell.ts",
    );
    link(module, true, &[Value("DEFAULT_EXEC_OUTCOMES")], "./exec-types.ts");
    link(module, true, types, "./exec-types.ts");
    TreeProjection {
        name: "classifyExec",
        entry: "call",
        operation: "classifyExec",
        input: "argv",
        default: "DEFAULT_EXEC_OUTCOMES",
        signature: Signature::new(
            vec![
                Parameter::required("argv", array(named("string"), true)),
                Parameter::required(
                    "outcomes",
                    applied(
                        "Readonly",
                        vec![applied("Record", vec![named("ExecCapability"), named("ExecOutcome")])],
                    ),
                ),
            ],
            named("ExecClassification"),
        ),
        comments: &[
            "Classify one command.",
            "@param argv - the exact argv, program first. A shell string is read through.",
            "@param outcomes - the capability-to-outcome mapping a deployment uses.",
        ],
        fields: &[
            Field::Value("capability"),
            Field::Lookup {
                name: "outcome",
                table: "outcomes",
                key: "capability",
            },
            Field::Value("program"),
            Field::Value("reason"),
            Field::Children("parts"),
        ],
    }
    .emit(module);
}

pub(in crate::facades::companions) fn shell(module: &mut Module) {
    link(module, false, &[Value("call")], "./internal/call.ts");
    let commands = || {
        use crate::render::{Syntax, Type as TsType};
        let command = TsType::Syntax(Syntax::Group(Box::new(array(named("string"), true))));
        array(command, true)
    };
    ControlledArray {
        name: "splitCommands",
        entry: "call",
        operation: "splitCommands",
        value: "argv",
        freeze_flag: "dynamic",
        items: "commands",
        items_type: array(array(named("string"), false), false),
        signature: Signature::new(
            vec![Parameter::required("argv", array(named("string"), true))],
            commands(),
        ),
        comments: &[
            "Every command an argv actually runs.",
            "",
            "A shell invocation carries its real command in a string, and that string can",
            "hold several. Splitting it with a pattern cannot work: `grep -E 'a|b'` puts a",
            "separator inside a quoted word, and a pattern either splits there — inventing",
            "commands out of a regex — or refuses to split anywhere a quote appears. The",
            "script is therefore walked one character at a time, so a separator only",
            "separates when nothing is quoting it.",
        ],
    }
    .emit(module);
    forward(
        module,
        "tokenizeScript",
        &[
            "Split a shell script into commands, respecting quotes and escapes.",
            "",
            "Deliberately not a shell parser: it does not expand, substitute, or",
            "understand control flow. It answers one question — which words belong to",
            "which command — and leaves the rest to the classifier, which treats anything",
            "it cannot read as something to ask about.",
        ],
        vec![Parameter::required("script", named("string"))],
        commands(),
        ResultView::Plain,
    );
}
