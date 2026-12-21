import type { GenerateOptions } from "../../contract/index.ts"
import type { ExperimentalProgramGrant } from "../../agent/tool/nested.ts"
import { admitEntry } from "./run-program-capabilities.ts"
export function programConfig(
  experimentalPrograms: readonly ExperimentalProgramGrant[] | undefined,
  nativeTools: NonNullable<GenerateOptions["tools"]>,
  toolChoice: GenerateOptions["toolChoice"],
  restricted?: boolean,
) {
  return experimentalPrograms && admitEntry({ experimentalPrograms, nativeTools, toolChoice, restricted }, "Programs").plan.programs
}
