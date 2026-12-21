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

// Only transfer data-backed catalogs. Getter-backed peers, annotations and
// optional output schemas keep the individual bridge and its error ordering.
export function catalogRows(tools: readonly Remote[]): string | undefined {
  const rows = []
  const inputs = []
  for (const tool of tools) {
    if (!tool || typeof tool !== 'object' || !absent(tool, 'annotations') || !absent(tool, 'outputSchema')) return
    const name: unknown = Object.getOwnPropertyDescriptor(tool, 'name')?.value
    const description: unknown = Object.getOwnPropertyDescriptor(tool, 'description')?.value
    const input: unknown = Object.getOwnPropertyDescriptor(tool, 'inputSchema')?.value
    if (typeof name !== 'string' || typeof description !== 'string' ||
      typeof input !== 'object' || input === null || Array.isArray(input)) return
    rows.push([name, description.trim()])
    inputs.push(input)
  }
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
