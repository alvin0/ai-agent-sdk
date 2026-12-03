import { getRustRuntime } from '../../internal/rust-runtime/index.ts'

export const MEMORY_PRIORITY = Object.freeze({
  objective: 0,
  constraint: 1,
  decision: 2,
  'next-step': 3,
  progress: 4,
  fact: 5,
})

type AgentMemoryKind = keyof typeof MEMORY_PRIORITY

interface AgentMemoryItem {
  readonly id: string
  readonly kind: AgentMemoryKind
  readonly content: string
  readonly createdAt: string
}

const memoryKind: Readonly<Record<AgentMemoryKind, number>> = {
  objective: 0,
  constraint: 1,
  decision: 2,
  fact: 3,
  progress: 4,
  'next-step': 5,
}

const compareDates = String.prototype.localeCompare
const stringify = JSON.stringify
const hostIntrinsics = isNativeFunction(compareDates, 'localeCompare') && isNativeFunction(stringify, 'stringify')
const prefixUnits = '-  []: '.length
const marker = '…'
const preamble = [
  '<task-memory>',
  'Retained context is background from earlier work. '
    + 'Newer user messages supersede conflicting objectives or constraints below. '
    + 'Follow the latest request and its output format.',
].join('\n')
const closing = '</task-memory>'

export function renderMemory(records: ReadonlyMap<string, AgentMemoryItem>, maxChars: number): string {
  if (!Number.isInteger(maxChars) || maxChars < 256) {
    throw new RangeError('agent memory render maxChars must be an integer >= 256')
  }
  const items = [...records.values()]
  if (items.length === 0) return ''
  const remaining = maxChars - preamble.length - closing.length - 2
  const lines = renderWithRust(items, remaining) ?? renderCompatible(items, remaining)
  return [preamble, ...lines, closing].join('\n')
}

function renderWithRust(items: readonly AgentMemoryItem[], remaining: number): string[] | undefined {
  const plan = getRustRuntime()?.planMemoryRender
  if (plan === undefined || !hostIntrinsics
    || String.prototype.localeCompare !== compareDates || JSON.stringify !== stringify) {
    return undefined
  }
  const ordered = localeOrder(items)
  if (ordered === undefined) return undefined
  const facts = new Float64Array(ordered.length * 2)
  for (const [index, item] of ordered.entries()) {
    facts[index * 2] = memoryKind[item.kind]
    facts[index * 2 + 1] = prefixUnits + item.kind.length + item.id.length
  }
  const escaped: string[] = []
  const windows = plan(remaining, facts, index => {
    const content = stringify(ordered[index]!.content)
    escaped[index] = content
    return content.length
  })
  const lines: string[] = []
  for (let offset = 0; offset < windows.length; offset += 4) {
    const index = windows[offset]!
    const content = memoryWindow(escaped[index]!, windows[offset + 1]!, windows[offset + 2]!, windows[offset + 3]!)
    lines.push(linePrefix(ordered[index]!) + content)
  }
  return lines
}

function isNativeFunction(value: (...args: never[]) => unknown, name: string): boolean {
  const code = Function.prototype.toString.call(value)
  return code.startsWith('function ' + name + '(') && code.includes('[native code]')
}

function localeOrder(items: readonly AgentMemoryItem[]): AgentMemoryItem[] | undefined {
  const groups = new Map<AgentMemoryKind, AgentMemoryItem[]>()
  for (const item of items) {
    if (!isDetachedMemoryRow(item)) return undefined
    const bucket = groups.get(item.kind)
    if (bucket === undefined) groups.set(item.kind, [item])
    else bucket.push(item)
  }
  return [...groups.values()].flatMap(bucket => bucket.sort((a, b) => a.createdAt.localeCompare(b.createdAt)))
}

function isDetachedMemoryRow(item: AgentMemoryItem): boolean {
  return typeof item.kind === 'string' && Object.hasOwn(memoryKind, item.kind)
    && typeof item.id === 'string' && typeof item.createdAt === 'string' && typeof item.content === 'string'
}

function renderCompatible(items: AgentMemoryItem[], remaining: number): string[] {
  const ordered = items.sort((a, b) =>
    MEMORY_PRIORITY[a.kind] - MEMORY_PRIORITY[b.kind] || a.createdAt.localeCompare(b.createdAt))
  const lines: string[] = []
  for (const item of ordered) {
    if (remaining <= 0) break
    const prefix = linePrefix(item)
    const contentBudget = Math.max(0, remaining - prefix.length - 1)
    const content = truncateMiddle(JSON.stringify(item.content), contentBudget)
    const line = prefix + content
    lines.push(line)
    remaining -= line.length + 1
  }
  return lines
}

function linePrefix(item: AgentMemoryItem): string {
  return `- ${item.kind} [${item.id}]: `
}

function truncateMiddle(value: string, maxChars: number): string {
  if (value.length <= maxChars) return value
  if (maxChars <= 1) return value.slice(0, maxChars)
  const head = Math.ceil((maxChars - marker.length) / 2)
  const tail = Math.floor((maxChars - marker.length) / 2)
  return memoryWindow(value, head, tail, 2)
}

function memoryWindow(content: string, head: number, tail: number, kind: number): string {
  if (kind === 0) return content
  if (kind === 1) return content.slice(0, head)
  return content.slice(0, head) + marker + content.slice(content.length - tail)
}
