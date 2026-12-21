use super::{Module, Packet, Signature};
use crate::render::{Member, quote, render_members};

pub(super) struct DriverClass {
    pub(super) name: &'static str,
    pub(super) driver: &'static str,
    pub(super) runtime: &'static str,
    pub(super) operation: &'static str,
    pub(super) constructor: Signature,
    pub(super) packet: &'static [Packet],
    pub(super) fields: Vec<Member>,
    pub(super) expose: &'static [&'static str],
    pub(super) methods: Vec<DriverMethod>,
}

pub(super) struct DriverMethod {
    pub(super) name: &'static str,
    pub(super) signature: Signature,
    pub(super) asynchronous: bool,
}

impl DriverClass {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            driver,
            runtime,
            operation,
            constructor,
            packet,
            fields,
            expose,
            methods,
        } = self;
        module.line(&format!("export class {name} {{"));
        let fields = render_members(&fields, &mut module.counts, 1, false);
        module.line(fields.trim_end());
        let constructor = constructor.parameters(module);
        let packet = super::shape::arguments(packet);
        let operation = quote(operation);
        module.line(&format!("  constructor({constructor}) {{"));
        module.line(&format!(
            "    this.{driver} = {runtime}().coreJsGlue({operation}, [{packet}]) as typeof this.{driver}"
        ));
        for field in expose {
            module.line(&format!("    this.{field} = this.{driver}.{field}"));
        }
        module.line("  }");
        for method in methods {
            let args = method.signature.arguments();
            let signature = method.signature.render(module);
            let prefix = if method.asynchronous { "async " } else { "" };
            let name = method.name;
            module.line(&format!(
                "  {prefix}{name}{signature} {{ return this.{driver}.{name}({args}) }}"
            ));
        }
        module.line("}");
    }
}

pub(super) struct ReceiverClass {
    pub(super) name: &'static str,
    pub(super) runtime: &'static str,
    pub(super) operation: &'static str,
    pub(super) constructor: Signature,
    pub(super) bindings: &'static [&'static str],
    pub(super) packet: &'static [Packet],
}

impl ReceiverClass {
    pub(super) fn emit(self, module: &mut Module) {
        let Self {
            name,
            runtime,
            operation,
            constructor,
            bindings,
            packet,
        } = self;
        let params = constructor.parameters(module);
        let bindings = bindings.join(", ");
        let packet = super::shape::arguments(packet);
        let operation = quote(operation);
        module.line(&format!("export class {name} {{"));
        module.line(&format!("  constructor({params}) {{"));
        module.line(&format!("    const {{ coreJsGlue, {bindings} }} = {runtime}()"));
        module.line(&format!("    coreJsGlue({operation}, [{packet}])"));
        module.line("  }");
        module.line("}");
    }
}
