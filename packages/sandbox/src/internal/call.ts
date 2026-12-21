import type { FileSystemEntry } from '../entries.ts'
import { SandboxPolicyError } from '../errors.ts'
import { requireSandboxRuntime } from './rust-runtime/index.ts'

type Reply<T> = { value: T } | { error: string }

// The host owns object identity and the lifetime of opaque approval tokens.
export const approvals = new WeakMap<object, { spent: boolean }>()

const localeCompare = String.prototype.localeCompare
function comparePaths(pairJson: string): number {
  const [left, right] = JSON.parse(pairJson) as [string, string]
  return localeCompare.call(left, right)
}

export function call<T>(operation: string, ...args: readonly unknown[]): T {
  const reply = JSON.parse(requireSandboxRuntime().sandboxCall(operation, JSON.stringify(args), comparePaths)) as Reply<T>
  if ('error' in reply) throw new SandboxPolicyError(reply.error)
  return reply.value
}

/** Transfer only the entry fields consumed by the portable resolver. */
export function policyEntries(entries: readonly FileSystemEntry[] | undefined): readonly FileSystemEntry[] | undefined {
  if (entries == null) return
  const packet = new Array<FileSystemEntry>(entries.length)
  for (let i = 0; i < packet.length; i++) {
    const { path, access } = entries[i]!
    packet[i] = { path, access }
  }
  return packet
}

export function freeze<T>(value: T): T {
  if (typeof value === 'object' && value !== null) {
    for (const child of Object.values(value)) freeze(child)
    Object.freeze(value)
  }
  return value
}

export function modeFact(value: unknown): string | null {
  return typeof value === 'string' ? value : null
}

/** Marshal invalid mode values without handing host objects to JSON.stringify. */
export function modeInput(value: unknown): string | null | undefined | { invalidMode: string } {
  if (value === undefined || value === null || typeof value === 'string') return value
  return { invalidMode: String(value) }
}

// Keep at most one Rust-compiled table per live defaults object. Only value
// fields are used as keys. Never retain approvals or mutable entry lists.
type Selector = string | undefined
type Row = [string | null, string | null, object]
interface Table {
  mode: Selector
  workspaceRoot: string
  network: Selector
  baseline: Selector
  rows: Map<Selector, Map<Selector, object>>
}
const tables = new WeakMap<object, Table>()
// Only materialize deployment tables on repeated roots. This one-string
// admission hint never supplies a result or retains a caller-owned object.
let lastRoot: string | undefined
const repeatedRoots = new WeakSet<object>()

type RequestFields = {
  sessionMode: unknown; mode: unknown; network: unknown; entries: readonly FileSystemEntry[] | undefined
  cwd: unknown; sessionId: unknown
}
type ConfigFields = { mode: unknown; workspaceRoot: string; entries: unknown; baseline: Selector; network: unknown }

type Vocabulary = readonly string[]
let modes: Vocabulary | undefined
let networks: Vocabulary | undefined
let pairs: readonly (readonly [string, string] | null)[] | undefined
function selector(values: Vocabulary, input: string | undefined) {
  return (input === undefined ? -2 : values.indexOf(input)) & 255
}

function scalar<T extends object>(workspaceRoot: string, mode: string, network: Selector,
  requested: Selector, requestedNetwork: Selector, entries?: readonly FileSystemEntry[]): T | undefined {
  const index = requireSandboxRuntime().sandboxPolicyIndex
  if (!index) return
  modes ??= call<Vocabulary>('modes')
  networks ??= call<Vocabulary>('networkModes')
  pairs ??= call<NonNullable<typeof pairs>>('sandboxScalars')
  const selectors = selector(modes, mode) | selector(networks, network) << 8 |
    selector(modes, requested) << 16 | selector(networks, requestedNetwork) << 24
  const result = pairs[entries ? Number(requireSandboxRuntime().sandboxCall('restrictionIndex',
    JSON.stringify([workspaceRoot, selectors, entries]), comparePaths)) : index(workspaceRoot, selectors)]
  if (result) return Object.freeze({ mode: result[0], workspaceRoot, network: result[1] }) as T
}

export function compiledChoice<T extends object>(owner: object,
  input: RequestFields, config: ConfigFields,
): T | undefined {
  if (input.sessionMode !== undefined || input.entries !== undefined || input.cwd !== undefined ||
    input.sessionId !== undefined || config.entries !== undefined || typeof config.workspaceRoot !== 'string' ||
    typeof config.mode !== 'string' || (config.network !== undefined && typeof config.network !== 'string') ||
    (config.baseline !== undefined && typeof config.baseline !== 'string') ||
    (input.mode !== undefined && typeof input.mode !== 'string') ||
    (input.network !== undefined && typeof input.network !== 'string')) return
  if (lastRoot !== config.workspaceRoot || !repeatedRoots.has(owner)) {
    if (lastRoot === config.workspaceRoot) repeatedRoots.add(owner)
    else lastRoot = config.workspaceRoot.length <= 1024 ? config.workspaceRoot : undefined
    if (config.baseline === undefined) {
      return scalar<T>(config.workspaceRoot, config.mode, config.network, input.mode, input.network)
    }
    return
  }
  let table = tables.get(owner)
  if (!table || table.mode !== config.mode || table.workspaceRoot !== config.workspaceRoot ||
    table.baseline !== config.baseline || table.network !== config.network) {
    const rows = new Map<Selector, Map<Selector, object>>()
    for (const [mode, network, value] of call<Row[]>('sandboxChoices', config, input)) {
      let choices = rows.get(mode ?? undefined)
      if (!choices) rows.set(mode ?? undefined, choices = new Map())
      choices.set(network ?? undefined, freeze(value))
    }
    table = { mode: config.mode, network: config.network, workspaceRoot: config.workspaceRoot, baseline: config.baseline, rows }
    tables.set(owner, table)
  }
  return table.rows.get(input.mode)?.get(input.network) as T | undefined
}

// A restriction list is normalized independently of cwd and deployment
// settings. Reuse only the immutable output of a successful unapproved
// resolution, and only when every scalar in the captured input still matches.
interface Restrictions {
  // Explicit cwd overrides the deployment root. Only successful Rust
  // normalizations are retained, scoped to this live restriction list.
  roots: Map<string, string>
  source: readonly FileSystemEntry[]
  value: readonly FileSystemEntry[]
}
const restrictions = new WeakMap<object, Restrictions>()

function remember(roots: Map<string, string>, cwd: unknown, root: string) {
  if (typeof cwd !== 'string' || cwd.length > 1024) return
  if (roots.size >= 64) roots.clear()
  roots.set(cwd, root)
}

function compareEntries(left: FileSystemEntry, right: FileSystemEntry) {
  return localeCompare.call(left.path, right.path)
}

export function withRestrictions<T extends { readonly workspaceRoot: string; readonly restrictions?: readonly FileSystemEntry[] }>(
  owner: readonly FileSystemEntry[], input: RequestFields, config: ConfigFields,
): T {
  const entries = input.entries
  const previous = restrictions.get(owner)
  if (entries && previous && entries.length === previous.source.length) {
    let index = 0
    while (index < entries.length && entries[index]?.path === previous.source[index]!.path &&
      entries[index]?.access === previous.source[index]!.access) index++
    if (index === entries.length) {
      const workspaceRoot = typeof input.cwd === 'string' ? previous.roots.get(input.cwd) : undefined
      if (workspaceRoot !== undefined) {
        // The table encodes only mode / network decisions. Supply a previously
        // admitted explicit root so an unused deployment root is never read by Rust.
        const base = tables.get(previous)?.workspaceRoot ?? workspaceRoot
        const choice = compiledChoice<T>(previous, { ...input, entries: undefined, cwd: undefined },
          { ...config, workspaceRoot: base })
        if (choice) return Object.freeze({ ...choice, workspaceRoot, restrictions: previous.value })
      }
      const policy = call<T>('resolveSandboxPolicy', { ...input, entries: undefined }, config)
      remember(previous.roots, input.cwd, policy.workspaceRoot)
      return Object.freeze({ ...policy, restrictions: previous.value })
    }
  }
  const runtime = requireSandboxRuntime()
  const scalarEntries = entries?.every(entry => typeof entry.path === 'string' && typeof entry.access === 'string')
  const borrow = scalarEntries && !('toJSON' in Object.prototype) && !('toJSON' in Array.prototype) &&
    (input.cwd === undefined || typeof input.cwd === 'string') && typeof config.workspaceRoot === 'string' &&
    (config.baseline === undefined || typeof config.baseline === 'string')
  const root = input.cwd ?? config.workspaceRoot
  const compact = borrow && entries && typeof root === 'string' && config.baseline === undefined &&
    input.sessionMode === undefined && typeof config.mode === 'string' &&
    (config.network === undefined || typeof config.network === 'string') &&
    (input.mode === undefined || typeof input.mode === 'string') &&
    (input.network === undefined || typeof input.network === 'string')
    ? scalar<T>(root, config.mode, config.network, input.mode, input.network, entries) : undefined
  const reply = compact ? { value: compact, borrowEntries: true } : JSON.parse(runtime.sandboxCall('resolveRestrictionGroups',
    JSON.stringify([borrow ? { ...input, borrowEntries: true } : input, config]), comparePaths)) as
      Reply<T> & { groups?: FileSystemEntry[][]; borrowEntries?: boolean }
  if ('error' in reply) throw new SandboxPolicyError(reply.error)
  let policy = compact ?? freeze(reply.value)
  if (borrow && reply.borrowEntries && entries) {
    // policyEntries detached these records from user objects. Keep the cache
    // snapshot in input order and sort a separate array of frozen records.
    const ordered = entries.slice()
    for (const entry of ordered) Object.freeze(entry)
    ordered.sort(compareEntries)
    policy = Object.freeze({ ...policy, restrictions: Object.freeze(ordered) })
  } else if (reply.groups) {
    // This typed reply contains two scalar fields per entry. The ordinary
    // resolver above still deep-freezes arbitrary values on the fallback path.
    const ordered = reply.groups.length === 1 ? reply.groups[0]! : []
    for (const group of reply.groups) {
      group.sort(compareEntries)
      for (const entry of group) {
        Object.freeze(entry)
        if (group !== ordered) ordered.push(entry)
      }
    }
    policy = Object.freeze({ ...policy, restrictions: Object.freeze(ordered) })
  }
  if (scalarEntries && entries && policy.restrictions && entries.length === policy.restrictions.length) {
    const roots = new Map<string, string>()
    remember(roots, input.cwd, policy.workspaceRoot)
    restrictions.set(owner, { roots, source: entries, value: policy.restrictions })
  }
  return policy
}
