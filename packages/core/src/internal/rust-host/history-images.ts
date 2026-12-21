import { agentPolicy, requireAgentRuntime } from './agent-policy.ts'
import { serializedBytes } from '../../agent/history/config.ts'
import { imageProjectionCaches } from '../../agent/history/image-retention.ts'
type Binding = <T>(name: string, ...args: unknown[]) => T
let binding: Binding | undefined
function createHost() {
  return { agentPolicy, serializedBytes, freezeWithContent, install, caches: imageProjectionCaches }
}
let host: ReturnType<typeof createHost> | undefined
export function historyImageEffects() {
  host ??= createHost()
  binding ??= requireAgentRuntime().coreJsGlue('historyImagesFactory', [host]) as Binding
  return host
}
export const historyImages: Binding = (name, ...args) => {
  if (!binding) historyImageEffects()
  return binding!(name, ...args)
}
function freezeWithContent(source: object, content: readonly unknown[], cloneContent: boolean): object {
  return Object.freeze({ ...source, content: cloneContent ? [...content] : content })
}

type Fields = {
  tag: string; leaf: string; children: string; containers: readonly unknown[]
  blocks: readonly unknown[]; envelope: string; context: [string, string]
}
type Row = Record<string, unknown>
type Entry = { placeholder: object; delta: number }
type Projection = [indices: Uint8Array, cache: WeakMap<object, Entry>, policy: object]

// Host reflection must honor iterators, repeated accessor reads and spread.
// Rust supplies the selectors, replacement window and placeholder renderer.
function install(this: object, fields: Fields, render: (api: object, policy: object, cache: WeakMap<object, Entry>, image: object) => Entry): void {
  const api = this
  function capture(input: unknown): Uint8Array {
    const marks: number[] = []
    function visit(value: unknown): void {
      if (Array.isArray(value)) {
        for (const child of value) visit(child)
        return
      }
      if (value === null || typeof value !== 'object') return
      const row = value as Row
      const leaf = row[fields.tag] === fields.leaf
      marks.push(Number(leaf))
      if (leaf) return
      const content = row[fields.children]
      if (Array.isArray(content)) {
        if (fields.containers.some(tag => row[fields.tag] === tag)) visit(content)
      } else if (fields.envelope in row && row[fields.envelope] !== undefined) {
        visit(row[fields.envelope])
        const [parent, child] = fields.context
        const result = row[parent] as Row | undefined
        if (Array.isArray(result?.[child])) visit(result[child])
      }
    }
    visit(input)
    return new Uint8Array(marks)
  }

  function writer(indices: Uint8Array, cache: WeakMap<object, Entry>, policy: object) {
    const span = indices.byteOffset % 4 ? new Uint8Array(indices) : indices
    const selected = new Uint32Array(span.buffer, span.byteOffset, span.byteLength / 4)
    const deltas = new Float64Array(selected.length)
    let ordinal = 0
    let next = 0
    function blocks(input: readonly Row[]): readonly object[] {
      let copied = false
      const output = input.map(block => {
        if (block[fields.tag] === fields.leaf) {
          if (ordinal++ !== selected[next]) return block
          const entry = cache.get(block) ?? render(api, policy, cache, block)
          deltas[next++] = entry.delta
          copied = true
          return entry.placeholder
        }
        if (fields.blocks.some(tag => block[fields.tag] === tag)) {
          const nested = blocks(block[fields.children] as readonly Row[])
          if (nested !== block[fields.children]) {
            copied = true
            return freezeWithContent(block, nested, true)
          }
        }
        return block
      })
      return copied ? Object.freeze(output) : input
    }
    function message(row: Row): object {
      const content = blocks(row[fields.children] as readonly Row[])
      return content === row[fields.children] ? row : freezeWithContent(row, content, false)
    }
    return { message, packet: (value: object) => ({ value, bytes: new Uint8Array(deltas.buffer, 0, next * 8) }) }
  }
  Object.assign(this, {
    capture,
    messages(rows: readonly Row[], ...plan: Projection) {
      const output = writer(...plan)
      return output.packet(Object.freeze(rows.map(output.message)))
    },
    event(event: Row, ...plan: Projection) {
      const output = writer(...plan)
      const message = output.message(event[fields.envelope] as Row)
      return output.packet(message === event[fields.envelope] ? event : Object.freeze({ ...event, [fields.envelope]: message }))
    },
  })
}
