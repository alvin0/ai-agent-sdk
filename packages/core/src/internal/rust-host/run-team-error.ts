import { ToolError } from "../../agent/tool/errors.ts"
import { AgentSdkError } from "../../errors/index.ts"

export type TeamFault = { name: string; message: string; code?: string }

/** Materialize the exception class and public fields named by Rust. */
export function teamError({ name, message, code }: TeamFault): Error {
  switch (name) {
    case "ModelArguments": return ToolError.respondToModel(message, code)
    case "LifecycleHookStop": return ToolError.fatal(message, code)
    case "RangeError": return new RangeError(message)
    case "TypeError": return new TypeError(message)
    case "AgentSdkError": return new AgentSdkError(message, code!)
    case "CodedError": return Object.assign(new Error(message), { code })
    default: return new Error(message)
  }
}
