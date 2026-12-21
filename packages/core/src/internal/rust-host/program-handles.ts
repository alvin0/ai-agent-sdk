import { toolContract } from "./tool-host-contract.ts"
import { checkGeneration, plainArguments, catalogIndex } from "./program-authority.ts"
import type { ProgramsHost } from "./run-program-host.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import type { ProgramCapabilities } from "./run-program-port.ts"
import type { NestedLoadResult } from "../../agent/tool/nested.ts"

export function programGenerations() {
  const ids = new WeakMap<ToolDefinition, number>()
  let next = 0
  return (tool: ToolDefinition) => {
    let id = ids.get(tool)
    if (id === undefined) {
      checkGeneration(next)
      id = next++
      ids.set(tool, id)
    }
    return id
  }
}

export function programAuthority(host: ProgramsHost, tools: readonly ToolDefinition[]) {
  const byName = catalogIndex(tools)
  function sourceGeneration(name: string): ReturnType<ProgramCapabilities["sourceGeneration"]> {
    const index = byName.get(name)
    if (index === undefined) return undefined
    const question = host.question
    const current = question?.name === name ? question : host.source(name)
    if (current === undefined) return undefined
    return { tool: index, generation: host.generation(current) }
  }

  return {
    sourceGeneration,
    plainArguments: (name: string, index: number) => plainArguments(host, tools[index], name),
  }
}

export const programClosed = () => new Error(toolContract().programClosed)
export const nestedClosed = () => new Error(toolContract().nestedClosed)

export function waitObserver(tool: ToolDefinition, observer?: (waiting: boolean) => void) {
  return tool.awaitsPerson ? observer : undefined
}

export function loadedChild(result: NestedLoadResult, capabilities: ProgramCapabilities, authorityError?: number) {
  if (authorityError !== undefined) throw capabilities.error(authorityError)
  // A failed load can be a different owner or a temporary generation mismatch.
  // Neither revokes the original owner’s handle. Rust alone authorizes loads.
  return result
}

export function replacementValue(tool: ToolDefinition, value: unknown) {
  const parse = tool.parse
  return parse !== undefined ? parse.call(tool, value) : value
}
