use std::{env, io, path::Path};

#[macro_use]
mod macros;
#[macro_use]
#[path = "../../rust/core/src/public_types/catalog.rs"]
mod catalog;
#[macro_use]
mod schema;
#[path = "companions.rs"]
mod companion_outputs;
mod facades;
mod projection;
#[path = "../../rust/core/src/protocol_ids.rs"]
mod protocol_ids;
mod render;
pub use projection::*;
mod types;
pub use types::*;

#[path = "../../rust/core/src/public_types/companions/mod.rs"]
pub mod companions;
#[path = "../../rust/core/src/public_types/composition/mod.rs"]
mod composition;
#[path = "../../rust/core/src/public_types/content/mod.rs"]
mod content;
#[path = "../../rust/core/src/public_types/hooks/mod.rs"]
mod hooks;
#[path = "../../rust/core/src/public_types/managed_team/mod.rs"]
mod managed_team;
#[path = "../../rust/core/src/public_types/session/mod.rs"]
mod session;
#[path = "../../rust/core/src/public_types/team/mod.rs"]
mod team;
pub use self::{composition::*, content::*, hooks::*, managed_team::*, session::*, team::*};

#[path = "../../rust/core/src/public_types/contracts/mod.rs"]
pub mod contracts;

mod public_types {
    pub use crate::*;
}

type Emitter = fn(&mut render::Module);
pub(crate) enum Output {
    Module(Emitter),
    Sections(&'static [Emitter]),
}

const PILOT_OUTPUTS: &[(&str, Output)] = &[
    (
        "packages/core/src/message/content.ts",
        Output::Module(content::emit_content),
    ),
    (
        "packages/core/src/agent/define/session-contract.ts",
        Output::Module(session::emit_session),
    ),
    (
        "packages/core/src/composition/agent/types.ts",
        Output::Module(composition::emit_composition),
    ),
    (
        "packages/core/src/agent/team/managed-types.ts",
        Output::Module(managed_team::emit_managed_team),
    ),
    ("packages/core/src/agent/team/types.ts", Output::Module(team::emit_team)),
];

fn main() -> io::Result<()> {
    let directory = env::args_os()
        .nth(1)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing output directory"))?;
    let directory = Path::new(&directory);
    let mut manifest = String::new();
    let mut totals = render::Counts::default();
    let mut index = 0;
    for (path, output) in PILOT_OUTPUTS
        .iter()
        .chain(contracts::outputs::OUTPUTS)
        .chain(companion_outputs::OUTPUTS)
    {
        let (mode, emitters) = match output {
            Output::Module(emit) => ("file", std::slice::from_ref(emit)),
            Output::Sections(emitters) => ("section", *emitters),
        };
        let mut module = render::Module::default();
        for (section, emit) in emitters.iter().enumerate() {
            if section > 0 {
                module.section();
            }
            emit(&mut module);
        }
        std::fs::write(directory.join(index.to_string()), module.finish())?;
        manifest.push_str(&format!("{mode} {path}\n"));
        totals.members += module.counts.members;
        totals.escapes += module.counts.escapes;
        index += 1;
    }
    if totals.escapes * 20 >= totals.members {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "free-text types must stay below five percent",
        ));
    }
    facades::write(directory, index, &mut manifest)?;
    std::fs::write(directory.join("manifest"), manifest)?;
    println!(
        "Public type syntax exceptions: {} / {} members",
        totals.escapes, totals.members
    );
    Ok(())
}
