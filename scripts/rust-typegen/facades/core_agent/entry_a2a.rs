use super::super::{Module, link};

pub(super) fn a2a_index(module: &mut Module) {
    module.module_docs(&[
        "@deprecated Local team orchestration moved to `../team/index.ts` because A2A",
        "names the wire protocol. This compatibility barrel will be removed at 1.0.0.",
    ]);
    link(module, true, &[], "../team/index.ts");
}
