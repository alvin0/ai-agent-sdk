import type { SandboxPolicy } from './policy.ts'
import type { WritableRootOptions } from './roots.ts'
import type { FileSystemEntry } from './entries.ts'
import { SandboxPolicyError } from './errors.ts'
import { requireSandboxRuntime } from './internal/rust-runtime/index.ts'

type Reply<T> = { value: T } | { error: string }

// The host owns object identity and the lifetime of opaque approval tokens.
export const approvals = new WeakMap<object, { spent: boolean }>()

const localeCompare = String.prototype.localeCompare
function comparePaths(pairJson: string): number {
  const [left, right] = JSON.parse(pairJson) as [string, string]
  return localeCompare.call(left, right)
}

export function call<T>(operation: string, ...args: readonly unknown[]): T {
  if (operation === 'grantLayers' || operation === 'writableRoots' || operation === 'unreadablePaths') {
    const [policy, options] = args as [SandboxPolicy, WritableRootOptions]
    return transfer(operation, [policyFields(policy), rootFields(options)])
  }
  if (operation === 'orderEntries') return entryList<T>(operation, args[0])
  if (operation === 'entriesWithin') return entryList<T>(operation, args[1], args[0])
  if (operation === 'accessFor' || operation === 'accessInLayers') {
    if (Array.isArray(args[1]) && args[1].every(hasAccess)) return transfer(operation, args)
    const values = [args[2]]
    const entries = encodeEntries(args[1], values)
    return values[transfer<number>(operation, [args[0], entries, 0])] as T
  }
  return transfer(operation, args)
}

// A policy can be a class whose fields JSON.stringify cannot see.
function policyFields(policy: SandboxPolicy) {
  const { mode, workspaceRoot, entries, restrictions, approvedEntries, baseline, network, sessionId } = policy
  return { mode, workspaceRoot, baseline, network, sessionId, entries: policyEntries(entries),
    restrictions: policyEntries(restrictions), approvedEntries: policyEntries(approvedEntries) }
}

function rootFields({ tempRoots, protectSubpaths, deniedPaths, allowAliasedWrites }: WritableRootOptions) {
  return { tempRoots, protectSubpaths, deniedPaths, allowAliasedWrites }
}

// Avoid reading a getter twice when checking for a JSON-compatible field.
function hasAccess(entry: FileSystemEntry) {
  return typeof Object.getOwnPropertyDescriptor(entry, 'access')?.value === 'string' &&
    typeof Object.getOwnPropertyDescriptor(entry, 'path')?.value === 'string'
}

// These operations only reorder or select access values. A slot preserves undefined across JSON.
function encodeEntries(entries: unknown, values: unknown[]) {
  if (!Array.isArray(entries)) return entries
  return entries.map(({ path, access }: FileSystemEntry) => ({ path, access: values.push(access) - 1 }))
}

function entryList<T>(operation: string, entries: unknown, ...prefix: unknown[]): T {
  const values: unknown[] = []
  const encoded = encodeEntries(entries, values)
  const rows = transfer<{ path: string; access: number }[]>(operation, [...prefix, encoded])
  return rows.map(({ path, access }) => ({ path, access: values[access] })) as T
}

function transfer<T>(operation: string, args: readonly unknown[]): T {
  const reply = JSON.parse(requireSandboxRuntime().sandboxCall(operation, JSON.stringify(args),
    comparePaths)) as Reply<T>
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

interface Choice {
  workspaceRoot: string
  mode: string
  network: Selector
  requested: Selector
  requestedNetwork: Selector
}

function scalar<T extends object>(choice: Choice, entries?: readonly FileSystemEntry[]): T | undefined {
  const { workspaceRoot } = choice
  const index = requireSandboxRuntime().sandboxPolicyIndex
  if (!index) return
  modes ??= call<Vocabulary>('modes')
  networks ??= call<Vocabulary>('networkModes')
  pairs ??= call<NonNullable<typeof pairs>>('sandboxScalars')
  const selectors = selector(modes, choice.mode) | selector(networks, choice.network) << 8 |
    selector(modes, choice.requested) << 16 | selector(networks, choice.requestedNetwork) << 24
  const result = pairs[entries ? Number(requireSandboxRuntime().sandboxCall('restrictionIndex',
    JSON.stringify([workspaceRoot, selectors, entries]), comparePaths)) : index(workspaceRoot, selectors)]
  return result ? Object.freeze({ mode: result[0], workspaceRoot, network: result[1] }) as T : undefined
}

const optionalText = (value: unknown): value is Selector => value === undefined || typeof value === 'string'

/** The four selectors, when neither record holds a value that only Rust can judge. */
function scalarChoice(input: RequestFields, config: ConfigFields, workspaceRoot: string): Choice | undefined {
  if (input.sessionMode !== undefined || typeof config.mode !== 'string' || !optionalText(config.network)) return
  if (!optionalText(input.mode) || !optionalText(input.network)) return
  return { workspaceRoot, mode: config.mode, network: config.network, requested: input.mode,
    requestedNetwork: input.network }
}

const plainRequest = (input: RequestFields, config: ConfigFields) => input.entries === undefined
  && input.cwd === undefined && input.sessionId === undefined && config.entries === undefined
  && typeof config.workspaceRoot === 'string' && optionalText(config.baseline)

const currentTable = (table: Table, choice: Choice, baseline: Selector) => table.mode === choice.mode
  && table.workspaceRoot === choice.workspaceRoot && table.baseline === baseline && table.network === choice.network

function compiledTable(owner: object, input: RequestFields, config: ConfigFields, choice: Choice): Table {
  const known = tables.get(owner)
  if (known && currentTable(known, choice, config.baseline)) return known
  const rows = new Map<Selector, Map<Selector, object>>()
  for (const [mode, network, value] of call<Row[]>('sandboxChoices', config, input)) {
    let choices = rows.get(mode ?? undefined)
    if (!choices) rows.set(mode ?? undefined, choices = new Map())
    choices.set(network ?? undefined, freeze(value))
  }
  const table = { mode: choice.mode, network: choice.network, workspaceRoot: choice.workspaceRoot,
    baseline: config.baseline, rows }
  tables.set(owner, table)
  return table
}

export function compiledChoice<T extends object>(owner: object,
  input: RequestFields, config: ConfigFields,
): T | undefined {
  const choice = plainRequest(input, config) ? scalarChoice(input, config, config.workspaceRoot) : undefined
  if (!choice) return
  if (lastRoot !== config.workspaceRoot || !repeatedRoots.has(owner)) {
    if (lastRoot === config.workspaceRoot) repeatedRoots.add(owner)
    else lastRoot = config.workspaceRoot.length <= 1024 ? config.workspaceRoot : undefined
    return config.baseline === undefined ? scalar<T>(choice) : undefined
  }
  const { rows } = compiledTable(owner, input, config, choice)
  return rows.get(choice.requested)?.get(choice.requestedNetwork) as T | undefined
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

type Restricted = { readonly workspaceRoot: string; readonly restrictions?: readonly FileSystemEntry[] }

function sameEntries(entries: readonly FileSystemEntry[], source: readonly FileSystemEntry[]): boolean {
  return entries.length === source.length && source.every(({ path, access }, index) =>
    entries[index]?.path === path && entries[index]?.access === access)
}

/** Resolve a request whose restriction list Rust has normalized before. */
function knownRestrictions<T extends Restricted>(owner: readonly FileSystemEntry[], input: RequestFields,
  config: ConfigFields): T | undefined {
  const previous = restrictions.get(owner)
  if (!input.entries || !previous || !sameEntries(input.entries, previous.source)) return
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

const borrowable = (input: RequestFields, config: ConfigFields) => !('toJSON' in Object.prototype)
  && !('toJSON' in Array.prototype) && optionalText(input.cwd) && typeof config.workspaceRoot === 'string'
  && optionalText(config.baseline)

/** policyEntries detached these records from user objects. Keep the cache
 * snapshot in input order and sort a separate array of frozen records. */
function sortBorrowed(entries: readonly FileSystemEntry[]): FileSystemEntry[] {
  const ordered = entries.slice()
  for (const entry of ordered) Object.freeze(entry)
  return ordered.sort(compareEntries)
}

/** This typed reply contains two scalar fields per entry. The ordinary
 * resolver still deep-freezes arbitrary values on the fallback path. */
function sortGroups(groups: FileSystemEntry[][]): FileSystemEntry[] {
  const ordered = groups.length === 1 ? groups[0]! : []
  for (const group of groups) {
    group.sort(compareEntries)
    for (const entry of group) {
      Object.freeze(entry)
      if (group !== ordered) ordered.push(entry)
    }
  }
  return ordered
}

const textEntry = (entry: FileSystemEntry) => typeof entry.path === 'string' && typeof entry.access === 'string'

function compactPolicy<T extends object>(input: RequestFields, config: ConfigFields,
  entries: readonly FileSystemEntry[]): T | undefined {
  const root = input.cwd ?? config.workspaceRoot
  if (typeof root !== 'string' || config.baseline !== undefined) return
  const choice = scalarChoice(input, config, root)
  return choice && scalar<T>(choice, entries)
}

function resolveGroups<T extends Restricted>(input: RequestFields, config: ConfigFields,
  borrowed: readonly FileSystemEntry[] | undefined): { value: T; ordered?: FileSystemEntry[] | undefined } {
  const compact = borrowed && compactPolicy<T>(input, config, borrowed)
  if (compact) return { value: compact, ordered: sortBorrowed(borrowed) }
  const reply = JSON.parse(requireSandboxRuntime().sandboxCall('resolveRestrictionGroups',
    JSON.stringify([borrowed ? { ...input, borrowEntries: true } : input, config]), comparePaths)) as
      Reply<T> & { groups?: FileSystemEntry[][]; borrowEntries?: boolean }
  if ('error' in reply) throw new SandboxPolicyError(reply.error)
  const value = freeze(reply.value)
  if (borrowed && reply.borrowEntries) return { value, ordered: sortBorrowed(borrowed) }
  return { value, ordered: reply.groups && sortGroups(reply.groups) }
}

export function withRestrictions<T extends Restricted>(
  owner: readonly FileSystemEntry[], input: RequestFields, config: ConfigFields,
): T {
  const known = knownRestrictions<T>(owner, input, config)
  if (known) return known
  const detached = input.entries?.every(textEntry) ? input.entries : undefined
  const borrowed = detached && borrowable(input, config) ? detached : undefined
  const { value, ordered } = resolveGroups<T>(input, config, borrowed)
  const policy = ordered ? Object.freeze({ ...value, restrictions: Object.freeze(ordered) }) : value
  if (detached && detached.length === policy.restrictions?.length) {
    const roots = new Map<string, string>()
    remember(roots, input.cwd, policy.workspaceRoot)
    restrictions.set(owner, { roots, source: detached, value: policy.restrictions })
  }
  return policy
}
