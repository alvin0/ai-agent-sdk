/** Durable, explicitly inspectable task memory kept outside compactable history. */

import type { UserMessage } from '../../message/index.ts'
import {
  assertMemoryCapacity, createMemoryCapacity, MEMORY_ITEM_TOO_LARGE, memoryIdSuccessor,
} from './memory-capacity.ts'
import { MEMORY_PRIORITY, renderMemory } from './memory-render.ts'

export type AgentMemoryKind =
  | 'objective'
  | 'constraint'
  | 'decision'
  | 'fact'
  | 'progress'
  | 'next-step'

export interface AgentMemorySeed {
  readonly id?: string
  readonly kind: AgentMemoryKind
  readonly content: string
}

export interface AgentMemoryItem {
  readonly id: string
  readonly kind: AgentMemoryKind
  readonly content: string
  readonly createdAt: string
  readonly updatedAt: string
}

export interface AgentMemorySnapshot {
  readonly version: 1
  readonly items: readonly AgentMemoryItem[]
  /** The application supplied the reserved original-objective record. */
  readonly explicitOriginalObjective?: true
}

export interface AgentMemoryConfigInput {
  /** Pin the first real user message as the original objective. Defaults to true. */
  readonly autoCaptureObjective?: boolean
  /** Maximum rendered memory characters injected into every model request. Defaults to 12,000. */
  readonly maxInjectedChars?: number
  /** Maximum retained memory records. Defaults to 1,024. */
  readonly maxItems?: number
  /** Maximum characters retained by one record. Defaults to 65,536. */
  readonly maxItemChars?: number
  /** Maximum cumulative retained content characters. Defaults to 1 MiB. */
  readonly maxStoredChars?: number
  readonly seed?: readonly AgentMemorySeed[]
}

export interface AgentMemoryConfig {
  readonly autoCaptureObjective: boolean
  readonly maxInjectedChars: number
  readonly maxItems: number
  readonly maxItemChars: number
  readonly maxStoredChars: number
  readonly seed: readonly AgentMemorySeed[]
}

export class AgentMemory {
  private readonly records = new Map<string, AgentMemoryItem>()
  private explicitOriginalObjective = false
  private recordRevision = 0
  private readonly limits: Pick<AgentMemoryConfig, 'maxItems' | 'maxItemChars' | 'maxStoredChars'>
  private readonly capacity: ReturnType<typeof createMemoryCapacity>

  constructor(
    seed: readonly AgentMemorySeed[] = [],
    limits: Partial<Pick<AgentMemoryConfig, 'maxItems' | 'maxItemChars' | 'maxStoredChars'>> = {},
  ) {
    this.limits = resolveMemoryLimits(limits)
    this.capacity = createMemoryCapacity(this.limits)
    for (const item of seed) this.remember(item)
  }

  static fromSnapshot(
    snapshot: AgentMemorySnapshot,
    limits: Partial<Pick<AgentMemoryConfig, 'maxItems' | 'maxItemChars' | 'maxStoredChars'>> = {},
  ): AgentMemory {
    validateSnapshot(snapshot)
    const memory = new AgentMemory([], limits)
    if (snapshot.items.length > memory.limits.maxItems) {
      throw new RangeError(`agent memory snapshot exceeds the ${memory.limits.maxItems}-item limit`)
    }
    const validated: ValidatedSeedFacts = { id: undefined, kind: undefined, content: undefined }
    for (const item of snapshot.items) memory.restoreItem(item, validated)
    const explicit = snapshot.explicitOriginalObjective === true
    if (explicit && memory.records.get('original-objective')?.kind !== 'objective') {
      throw new TypeError(EXPLICIT_OBJECTIVE_ERROR)
    }
    memory.explicitOriginalObjective = explicit
    return memory
  }

  /** Add or update one stable memory item. Supplying the same id is an upsert. */
  remember(input: AgentMemorySeed): AgentMemoryItem {
    const item = this.store(input)
    if (item.id === 'original-objective') this.explicitOriginalObjective = item.kind === 'objective'
    return item
  }

  private store(input: AgentMemorySeed): AgentMemoryItem {
    const validatedId = validateSeedId(input)
    const validatedKind = validateSeedKind(input)
    validateSeedContent(input)
    const explicitId = input.id
    const generatedId = explicitId == null ? this.capacity.nextId() : undefined
    const id = explicitId ?? `memory-${generatedId}`
    const content = input.content.trim()
    const revision = this.recordRevision
    const previous = this.records.get(id)
    let planned = this.planStore(id, content, previous)
    const at = new Date().toISOString()
    const kind = input.kind
    const item = Object.freeze({
      id,
      kind,
      content,
      createdAt: previous?.createdAt ?? at,
      updatedAt: at,
    })
    let existing = previous !== undefined
    const issuedRevision = this.recordRevision
    if (issuedRevision !== revision) {
      // The clock, kind getter, or freeze may have committed another write.
      const latest = this.records.get(id)
      existing = latest !== undefined
      planned = this.planStore(id, content, latest)
    }
    if (typeof content !== 'string' || content.length === 0) throw new TypeError(MEMORY_CONTENT_ERROR)
    validateSelectedId(explicitId, validatedId)
    validateSelectedKind(kind, validatedKind)
    if (this.recordRevision !== issuedRevision) {
      const latest = this.records.get(id)
      existing = latest !== undefined
      planned = this.planStore(id, content, latest)
    }
    this.capacity.commit(existing, planned, generatedId ?? id)
    this.records.set(id, item)
    this.recordRevision++
    return item
  }

  private planStore(id: string, content: string, previous: AgentMemoryItem | undefined): number {
    const planned = this.capacity.check(previous?.content.length ?? -1, content.length)
    assertMemoryCapacity(planned, id, this.limits, false)
    return planned
  }

  private restoreItem(item: AgentMemoryItem, validated: ValidatedSeedFacts): void {
    validateSeed(item, validated)
    const validatedCreatedAt = validateTimestamp(item.createdAt)
    const validatedUpdatedAt = validateTimestamp(item.updatedAt)
    const id = item.id
    if (this.records.has(id)) throw new TypeError(`duplicate agent memory id '${item.id}'`)
    if (typeof id !== 'string') throw new TypeError(MEMORY_ID_ERROR)
    const content = item.content
    if (typeof content !== 'string') throw new TypeError(MEMORY_CONTENT_ERROR)
    const status = this.capacity.restore(-1, content.length, id)
    assertMemoryCapacity(status, status === MEMORY_ITEM_TOO_LARGE ? item.id : id, this.limits, true)
    const { kind, createdAt, updatedAt } = item
    validateRestoredSeed(id, kind, content, validated)
    if (createdAt !== validatedCreatedAt) validateTimestamp(createdAt)
    if (updatedAt !== validatedUpdatedAt) validateTimestamp(updatedAt)
    this.records.set(id, Object.freeze({ id, kind, content, createdAt, updatedAt }))
  }

  forget(id: string): boolean {
    const item = this.records.get(id)
    if (item === undefined) return false
    this.capacity.forget(item.content.length)
    this.records.delete(id)
    this.recordRevision++
    if (id === 'original-objective') this.explicitOriginalObjective = false
    return true
  }

  items(): readonly AgentMemoryItem[] {
    return Object.freeze([...this.records.values()])
  }

  snapshot(): AgentMemorySnapshot {
    return Object.freeze({
      version: 1,
      items: Object.freeze(this.items().map(item => Object.freeze(structuredClone(item)))),
      ...(this.explicitOriginalObjective ? { explicitOriginalObjective: true as const } : {}),
    })
  }

  /** Capture the first user request verbatim enough to survive every later compaction. */
  captureOriginalObjective(message: UserMessage): AgentMemoryItem | undefined {
    if ([...this.records.values()].some(item => item.kind === 'objective')) return undefined
    return this.store({
      id: 'original-objective',
      kind: 'objective',
      content: this.objectiveText(message),
    })
  }

  /** @internal Keep a pending prompt's automatically captured objective in sync with its rewrite. */
  rewriteCapturedObjective(originals: readonly UserMessage[], rewritten: UserMessage): void {
    const captured = this.records.get('original-objective')
    if (this.explicitOriginalObjective || captured?.kind !== 'objective') return
    const content = this.objectiveText(rewritten)
    if (captured.content !== content && originals.some(original => captured.content === this.objectiveText(original))) {
      this.store({ id: captured.id, kind: 'objective', content })
    }
  }

  private objectiveText(message: UserMessage): string {
    const text = collectTextPrefix(message, this.limits.maxItemChars).trim()
    return text || '[The original request contained non-text input.]'
  }

  /** Render bounded pinned context, ordered by importance rather than insertion accident. */
  render(maxChars = 12_000): string {
    return renderMemory(this.records, maxChars)
  }
}

export function resolveMemoryConfig(input: AgentMemoryConfigInput | undefined): AgentMemoryConfig {
  const maxInjectedChars = input?.maxInjectedChars ?? 12_000
  validateInjectedLimit(maxInjectedChars)
  const limits = resolveMemoryLimits(input ?? {})
  const ids = new Set<string>()
  let nextId = 1
  let storedChars = 0
  const seed = Object.freeze([...(input?.seed ?? [])].map(item => {
    validateSeed(item)
    const id = item.id ?? `memory-${nextId++}`
    const successor = memoryIdSuccessor(id)
    if (successor !== undefined) nextId = Math.max(nextId, successor)
    if (ids.has(id)) throw new TypeError(`duplicate agent memory seed id '${id}'`)
    ids.add(id)
    const chars = item.content.trim().length
    if (chars > limits.maxItemChars) {
      throw new RangeError(`agent memory seed '${id}' exceeds the ${limits.maxItemChars}-character limit`)
    }
    storedChars += chars
    if (storedChars > limits.maxStoredChars) {
      throw new RangeError(`agent memory seed exceeds the ${limits.maxStoredChars}-character limit`)
    }
    return Object.freeze({
      ...(item.id === undefined ? {} : { id: item.id }),
      kind: item.kind,
      content: item.content,
    })
  }))
  if (seed.length > limits.maxItems) {
    throw new RangeError(`agent memory seed exceeds the ${limits.maxItems}-item limit`)
  }
  return Object.freeze({
    autoCaptureObjective: input?.autoCaptureObjective ?? true,
    maxInjectedChars,
    ...limits,
    seed,
  })
}

const MEMORY_ID_ERROR = 'agent memory id must be non-empty, at most 256 characters, and contain no whitespace'
const MEMORY_CONTENT_ERROR = 'agent memory content must be a non-empty string'
const EXPLICIT_OBJECTIVE_ERROR = 'explicitOriginalObjective requires an original-objective memory item'

interface ValidatedSeedFacts {
  id: string | undefined
  kind: AgentMemoryKind | undefined
  content: string | undefined
}

function validateSeedId(input: AgentMemorySeed): string | undefined {
  let typed: string | undefined
  let trimmed: string | undefined
  let sized: string | undefined
  let scanned: string | undefined
  if (input.id !== undefined && (typeof (typed = input.id) !== 'string'
    || (trimmed = input.id).trim().length === 0 || (sized = input.id).length > 256 || /\s/.test(scanned = input.id))) {
    throw new TypeError(MEMORY_ID_ERROR)
  }
  // A getter can return a different string for each check. Only reuse a value all checks saw.
  return typed === trimmed && typed === sized && typed === scanned ? typed : undefined
}

function validateSeedKind(input: AgentMemorySeed): AgentMemoryKind {
  let kind: AgentMemoryKind
  if (!Object.hasOwn(MEMORY_PRIORITY, kind = input.kind)) {
    throw new TypeError(`unsupported agent memory kind '${String(input.kind)}'`)
  }
  return kind
}

function validateSeedContent(input: AgentMemorySeed): string | undefined {
  let typed: string
  let trimmed: string
  if (typeof (typed = input.content) !== 'string' || (trimmed = input.content).trim().length === 0) {
    throw new TypeError(MEMORY_CONTENT_ERROR)
  }
  return typed === trimmed ? typed : undefined
}

function validateSeed(input: AgentMemorySeed, validated?: ValidatedSeedFacts): void {
  const id = validateSeedId(input)
  const kind = validateSeedKind(input)
  const content = validateSeedContent(input)
  if (validated !== undefined) {
    validated.id = id
    validated.kind = kind
    validated.content = content
  }
}

function validateSelectedId(id: string | undefined, validated: string | undefined): void {
  if (id == null) return
  if (typeof id !== 'string' || (id !== validated && (id.trim().length === 0 || id.length > 256 || /\s/.test(id)))) {
    throw new TypeError(MEMORY_ID_ERROR)
  }
}

function validateSelectedKind(kind: AgentMemoryKind, validated: AgentMemoryKind | undefined): void {
  if (typeof kind !== 'string' || (kind !== validated && !Object.hasOwn(MEMORY_PRIORITY, kind))) {
    throw new TypeError(`unsupported agent memory kind '${String(kind)}'`)
  }
}

function validateRestoredSeed(id: string, kind: AgentMemoryKind, content: string, validated: ValidatedSeedFacts): void {
  validateSelectedId(id, validated.id)
  validateSelectedKind(kind, validated.kind)
  if (content !== validated.content && content.trim().length === 0) throw new TypeError(MEMORY_CONTENT_ERROR)
}

function resolveMemoryLimits(
  input: Partial<Pick<AgentMemoryConfig, 'maxItems' | 'maxItemChars' | 'maxStoredChars'>>,
): Pick<AgentMemoryConfig, 'maxItems' | 'maxItemChars' | 'maxStoredChars'> {
  const maxItems = positiveInteger(input.maxItems ?? 1_024, 'maxItems')
  const maxItemChars = positiveInteger(input.maxItemChars ?? 65_536, 'maxItemChars')
  const maxStoredChars = positiveInteger(input.maxStoredChars ?? 1024 * 1024, 'maxStoredChars')
  if (maxItemChars > maxStoredChars) {
    throw new RangeError('agent memory maxItemChars must not exceed maxStoredChars')
  }
  return Object.freeze({ maxItems, maxItemChars, maxStoredChars })
}

function positiveInteger(value: number, name: string): number {
  if (!Number.isSafeInteger(value) || value < 1) {
    throw new RangeError(`agent memory ${name} must be a positive safe integer`)
  }
  return value
}

function validateTimestamp(value: unknown): string {
  if (typeof value === 'string' && value.length > 0 && value.length <= 64) {
    const parsed = Date.parse(value)
    if (Number.isFinite(parsed)) {
      try {
        if (new Date(parsed).toISOString() === value) return value
      } catch { /* Reject timestamps the host cannot express in ISO form. */ }
    }
  }
  throw new TypeError('agent memory timestamps must be bounded ISO date strings')
}

function collectTextPrefix(message: UserMessage, maxChars: number): string {
  const marker = '…[objective truncated]'
  let text = ''
  let truncated = false
  for (const block of message.content) {
    if (block.type !== 'text') continue
    const separator = text.length === 0 ? '' : '\n'
    const remaining = maxChars - text.length
    if (separator.length + block.text.length <= remaining) {
      text += separator + block.text
      continue
    }
    const available = Math.max(0, remaining - separator.length - marker.length)
    text += separator + block.text.slice(0, available) + marker.slice(0, Math.max(0,
      remaining - separator.length - available))
    truncated = true
    break
  }
  return truncated ? text.slice(0, maxChars) : text
}

function validateSnapshot(snapshot: AgentMemorySnapshot): void {
  if (typeof snapshot !== 'object' || snapshot === null
    || snapshot.version !== 1 || !Array.isArray(snapshot.items)
    || (snapshot.explicitOriginalObjective !== undefined && snapshot.explicitOriginalObjective !== true)) {
    throw new TypeError('unsupported agent memory snapshot')
  }
  if (snapshot.explicitOriginalObjective && !snapshot.items.some(item => item?.id === 'original-objective'
    && item.kind === 'objective')) {
    throw new TypeError(EXPLICIT_OBJECTIVE_ERROR)
  }
}

function validateInjectedLimit(maxInjectedChars: number): void {
  if (!Number.isInteger(maxInjectedChars) || maxInjectedChars < 256) {
    throw new RangeError('agent memory maxInjectedChars must be an integer >= 256')
  }
}
