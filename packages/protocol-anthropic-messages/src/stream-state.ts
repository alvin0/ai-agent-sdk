import { getPersistentWireRuntime, type WireRuntime } from './internal/rust-runtime.ts'
import type { OpenBlock } from './stream-blocks.ts'

export interface StreamEntry {
  readonly index: number
  readonly slot: number
  readonly block: OpenBlock
}

type StreamCore = InstanceType<WireRuntime['AnthropicStream']>

/** Keep native identifiers in the host, assigning reusable keys for Rust. */
class NativeKeys {
  private readonly active = new Map<string, { key: number; references: number }>()
  private readonly released: number[] = []
  private next = 0

  get(id: string): number | undefined { return this.active.get(id)?.key }

  retain(id: string): number {
    const existing = this.active.get(id)
    if (existing !== undefined) {
      existing.references++
      return existing.key
    }
    const key = this.released.pop() ?? this.next++
    this.active.set(id, { key, references: 1 })
    return key
  }

  release(id: string): void {
    const existing = this.active.get(id)
    if (existing === undefined) return
    existing.references--
    if (existing.references === 0) {
      this.active.delete(id)
      this.released.push(existing.key)
    }
  }
}

/** Bridge slot decisions without copying the host's block and replay objects. */
export class AnthropicBlocks {
  private readonly entries = new Map<number, StreamEntry>()
  private readonly slots: StreamEntry[] = []
  private readonly core: StreamCore | undefined
  private nativeKeys: NativeKeys | undefined
  private readonly jsonOutput: boolean
  private sawAnswer = false

  constructor(jsonOutput: boolean) {
    this.jsonOutput = jsonOutput
    const runtime = getPersistentWireRuntime()
    this.core = runtime === undefined ? undefined : new runtime.AnthropicStream(jsonOutput)
  }

  get(index: number): StreamEntry | undefined { return this.entries.get(index) }

  insert(index: number, block: OpenBlock): void {
    const previous = this.entries.get(index)
    const entry = { index: index === 0 ? 0 : index, slot: previous?.slot ?? this.entries.size, block }
    if (this.core !== undefined) {
      if (previous?.block.kind === 'native-tool-call') this.nativeKeys?.release(previous.block.callId)
      const nativeKey = block.kind === 'native-tool-call'
        ? (this.nativeKeys ??= new NativeKeys()).retain(block.callId) : undefined
      this.core.opened(entry.slot, nativeKey)
      this.slots[entry.slot] = entry
    }
    this.entries.set(index, entry)
  }

  nativeOwner(callId: string): StreamEntry | undefined {
    if (this.core === undefined) {
      for (const entry of this.entries.values()) {
        if (entry.block.kind === 'native-tool-call' && entry.block.callId === callId) return entry
      }
      return undefined
    }
    const key = this.nativeKeys?.get(callId)
    return key === undefined ? undefined : this.slots[this.core.nativeOwner(key)]
  }

  * pendingNative(): Generator<StreamEntry> {
    const core = this.core
    if (core === undefined) {
      for (const entry of this.entries.values()) {
        if (entry.block.kind === 'native-tool-call' && !entry.block.closed) yield entry
      }
      return
    }
    let slot = core.nextNative(0)
    while (slot >= 0) {
      const entry = this.slots[slot]
      if (entry === undefined) throw new Error('Anthropic binding returned an unknown open slot')
      yield entry
      slot = core.nextNative(slot + 1)
    }
  }

  close(entry: StreamEntry, isAnswer: boolean): boolean {
    if (this.core !== undefined) return this.core.close(entry.slot, isAnswer)
    if (entry.block.closed) return false
    entry.block.closed = true
    this.sawAnswer ||= isAnswer
    return true
  }

  shouldRecover(endTurn: boolean): boolean {
    return this.core?.canRecoverJson(endTurn) ?? (this.jsonOutput && !this.sawAnswer && endTurn)
  }

  nextIndex(): number { return Math.max(-1, ...this.entries.keys()) + 1 }

  finish(stop: number): number {
    return this.core?.finish(stop) ?? (this.entries.size === 0 ? 4 : stop)
  }

  free(): void { this.core?.free?.() }
}
