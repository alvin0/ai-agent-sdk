use super::super::{Hook, Module, Type, applied, emit_hooks, named};
use crate::render::{Argument, Declaration, Generic, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [
        [LocalMemberRuntime], [RemoteMemberRuntime], [AddressableMember]
    ] from "./team-runtime-types.ts");
    ts_link!(module, type_only [[TeamSessionPort], [TeamMemberAttachmentOptions]] from "./contracts.ts");
    ts_link!(module, type_only [[AgentTeamEvent], [AgentTeamMember], [LinkAgentOptions]] from "./types.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    ts_link!(module, mixed [[memberName], [boundedString]] from "./common.ts");
    struct RosterOptions;
    impl Declaration for RosterOptions {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "RosterOptions",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "id",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "maxMembers",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxMetadataBytes",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "emit",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "event",
                                optional: false,
                                rest: false,
                                ty: named("AgentTeamEvent"),
                            }],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<RosterOptions>();
    struct RosterView;
    impl Declaration for RosterView {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "RosterView",
                docs: &[],
                generic: vec![Generic {
                    name: "T",
                    constraint: None,
                    default: None,
                }],
                bases: vec![],
                members: vec![
                    Member {
                        name: "get",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "name",
                                optional: false,
                                rest: false,
                                ty: named("string"),
                            }],
                            Box::new(Type::Union(vec![named("T"), named("undefined")])),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "values",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(vec![], Box::new(applied("Iterable", vec![named("T")]))),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<RosterView>();
    emit_hooks(
        module,
        "hooks",
        &[Hook::Value("memberName"), Hook::Value("boundedString")],
    );
    let binding = "export interface TeamRoster {
  readonly locals: RosterView<LocalMemberRuntime>
  readonly remotes: RosterView<RemoteMemberRuntime>
  attach(session: TeamSessionPort, options?: TeamMemberAttachmentOptions): void
  linkAgent(options: LinkAgentOptions): () => void
  detach(name: string): void
  members(): readonly AgentTeamMember[]
  requireLocalMember(name: string): LocalMemberRuntime
  requireAddress(name: string): AddressableMember
  releaseSlot(name: string): boolean
  reserveSlot(name: string): void
  unlink(name: string, slot: number): void
  clear(): void
}
export const TeamRoster = function (options: RosterOptions) {
  return agentGlue('teamRoster', [options], hooks) as TeamRoster
} as unknown as new (options: RosterOptions) => TeamRoster";
    for line in binding.lines() {
        module.line(line);
    }
}
