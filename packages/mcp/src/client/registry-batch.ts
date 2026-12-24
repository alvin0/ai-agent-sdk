import { isJsonValue } from '@alvin0/ai-agent-sdk-core'
import type { ToolDefinition, ToolRegistry } from '@alvin0/ai-agent-sdk-core/tools'

type Definitions = readonly ToolDefinition<never>[]
type Register = (this: ToolRegistry, definitions: Definitions) => { snapshot: Definitions; dispose(): void }
const batch = Symbol.for('@alvin0/ai-agent-sdk/register-tool-batch')

export function registerCatalog(registry: ToolRegistry, definitions: Definitions) {
  const register = Reflect.get(registry, batch) as Register
  if (!register) {
    const dispose = registry.registerAll(definitions)
    return { snapshot: registry.names().map(name => registry.get(name)!), dispose }
  }
  return register.call(registry, definitions)
}

interface Remote {
  readonly name: string
  readonly description?: string
  readonly inputSchema: object
}

// Some transports materialize absent optionals as own undefined data
// properties. Inherited properties and accessors must keep normal lookup.
function absent(tool: object, key: string): boolean {
  if (!(key in tool)) return true
  const property = Object.getOwnPropertyDescriptor(tool, key)
  return !!property && 'value' in property && property.value === undefined
}

const ownValue = (tool: object, key: string): unknown => Object.getOwnPropertyDescriptor(tool, key)?.value

/** Add a data-backed tool to the packet. False for a tool that needs the individual bridge. */
function addTool(tool: Remote, rows: [string, string][], inputs: object[]): boolean {
  if (!tool || typeof tool !== 'object' || !absent(tool, 'annotations') || !absent(tool, 'outputSchema')) return false
  const name = ownValue(tool, 'name')
  const description = ownValue(tool, 'description')
  const input = ownValue(tool, 'inputSchema')
  if (typeof name !== 'string' || typeof description !== 'string') return false
  if (typeof input !== 'object' || input === null || Array.isArray(input)) return false
  rows.push([name, description.trim()])
  inputs.push(input)
  return true
}

// Only transfer data-backed catalogs. Getter-backed peers, annotations and
// optional output schemas keep the individual bridge and its error ordering.
export function catalogRows(tools: readonly Remote[]): string | undefined {
  const rows: [string, string][] = []
  const inputs: object[] = []
  for (const tool of tools) if (!addTool(tool, rows, inputs)) return
  return isJsonValue(inputs) ? JSON.stringify(rows) : undefined
}

interface Callbacks {
  readonly hooks: object
  readonly owner: { toolCallTimeoutMs: number; generation(): object }
  parse(value: unknown): unknown
  execute(target: object, args: unknown, context: unknown): unknown
  render(value: unknown): string
  meta(target: object): unknown
}

export function bindCatalog(binding: Callbacks, tools: readonly Remote[], rows: readonly [string, string][]) {
  const { owner, hooks } = binding
  const generation = owner.generation()
  return rows.map(([name, description], index) => {
    const remote = tools[index]!
    const target = { owner, hooks, generation, remote }
    return {
      name, description, parameters: structuredClone(remote.inputSchema), timeoutMs: owner.toolCallTimeoutMs,
      parse: binding.parse.bind(undefined), execute: binding.execute.bind(undefined, target),
      render: binding.render.bind(undefined), meta: binding.meta.bind(undefined, target),
    }
  })
}
