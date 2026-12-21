import { toolContract } from "./tool-host-contract.ts"
import { captured } from "../../agent/tool/callback-binding.ts"
import type { ToolDefinition } from "../../agent/tool/definition.ts"
import type { ProgramsHost } from "./run-program-host.ts"
// Eligibility and failure classification remain charged. The port owns handles only.
import { errorCodeOf, messageOf } from "../../errors/thrown-value.ts"
import type { ChildHost, ProgramCapabilities, ProgramPublication } from "./run-program-port.ts"
import type { NestedToolPort } from "../../agent/tool/nested.ts"
import { jsonDescriptorFacts } from "../../primitives/json-check.ts"
const { parse, stringify } = JSON

export function childRequest(name: string, args: Parameters<NestedToolPort["call"]>[1],
  options: Parameters<NestedToolPort["call"]>[2], generation: ChildHost["generation"],
  capabilities: ProgramCapabilities, publication?: ProgramPublication,
) {
  const observation = publication?.observation
  const facts = jsonDescriptorFacts(args)
  // Never stringify a graph with unobserved reads, cycles or non-JSON scalars.
  const source = generation(name)
  const request = JSON.stringify({
    name, ...source, arguments: { kind: "json", facts, value: facts === 0 ? args : undefined },
    retain: options?.retain === true,
  })
  const stamp = publication === undefined ? undefined : JSON.stringify(publication.stamp())
  // Check stability after serialization and the clock read.
  const plain = observation === undefined && source.generation !== undefined && JSON.parse === parse &&
    JSON.stringify === stringify && !("toJSON" in Object.prototype) && capabilities.plainArguments(name, source.generation.tool)
  const input = plain ? request.slice(0, -1) + ',"plainArguments":true}' : request
  return { input, stamp }
}

export function childFailure(failure: unknown) {
  return Object.freeze({ ok: false as const, code: errorCodeOf(failure) ?? toolContract().childError, message: messageOf(failure) })
}

export function checkGeneration(next: number) {
  if (next > toolContract().limit) throw new RangeError(toolContract().missing.generation)
}
export function plainArguments(host: ProgramsHost, tool: ToolDefinition | undefined, name: string) {
  return tool !== undefined && captured.has(tool) && !("parse" in tool) && !("isConcurrencySafe" in tool) && !("awaitsPerson" in tool)
    && host.plainSource?.(name) === tool
}

export function requiredProgramValue<T>(value: T | undefined): T {
  if (value === undefined) throw new Error(toolContract().missing.value)
  return value
}

export function requiredProgramTool(tool: ToolDefinition | undefined) {
  if (tool === undefined) throw new Error(toolContract().missing.tool)
  return tool
}

export function programArgumentId(id: number) {
  if (id > toolContract().limit) throw new RangeError(toolContract().missing.argument)
  return id
}

export function waitTransitions(notify: (waiting: boolean) => void) {
  let active = 0
  return (waiting: boolean) => {
    if (waiting ? ++active === 1 : --active === 0) notify(waiting)
  }
}

// Same last generation as Exposure::grants for custom catalogs. Grant
// duplicates are rejected separately during Rust admission.
export function catalogIndex(tools: readonly ToolDefinition[]) {
  return new Map(tools.map((tool, index) => [tool.name, index]))
}
