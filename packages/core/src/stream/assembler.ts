/**
 * The single canonical chunk-to-message assembly algorithm.
 *
 * Every consumer that needs a finished message from a stream uses this, so that
 * "what the user saw streaming" and "what got stored in history" cannot drift
 * apart. Feed it every chunk, then read {@link BlockAssembler.blocks},
 * {@link BlockAssembler.message}, `usage`, and `finish` once the stream ends  Eor
 * {@link BlockAssembler.interruptedBlocks} when cancellation cut it short.
 *
 * @module ai-agent-sdk/core/stream/assembler
 */

import { getPersistentRustRuntime, type BlockCloseLedger } from '../internal/rust-runtime/index.ts'
import type { AssistantTextPhase, ContentBlock, ReasoningKind } from '../message/content.ts'
import { createMessage, type Message, type MessageSource } from '../message/message.ts'
import { ToolCallId } from '../primitives/brand.ts'
import { assertNever } from '../primitives/never.ts'
import type { FinishReason, ReplayEnvelope, StreamChunk, TokenUsage } from './chunk.ts'
import { TextAccumulator } from './text-accumulator.ts'
import { BeforeNativeCall, BlockProjection, planBlockProjection, planCanonicalText } from './block-projection.ts'

interface PartialBlock {
  blockType: string
  text: TextAccumulator
  textPhase?: AssistantTextPhase
  /** Label shared by every reasoning delta; `mixed` once two disagree or one has none. */
  reasoningKind?: ReasoningKind | 'mixed'
  reasoningSeen?: boolean
  toolCallId?: ToolCallId
  toolCallName?: string
  toolCallArguments: TextAccumulator
  closeSlot?: number
  /** Mirror of the close ledger's decision for the hot delta path. */
  acceptsDelta: boolean
  /** Set by `block-end`  Eauthoritative, and freezes this partial against further deltas. */
  block?: ContentBlock
}

/**
 * A block cut off before `block-end` keeps a label only when every delta
 * carried the same one: raw reasoning mixed into a summary is not a summary.
 */
function mergeReasoningKind(partial: PartialBlock, kind: ReasoningKind | undefined): ReasoningKind | 'mixed' {
  if (kind === undefined) return 'mixed'
  return !partial.reasoningSeen || partial.reasoningKind === kind ? kind : 'mixed'
}

/**
 * Incrementally assembles {@link StreamChunk}s into {@link ContentBlock}s and a
 * final assistant {@link Message}.
 *
 * Tolerant by design: it accepts delta-only protocols that never send
 * `block-start`, and it IGNORES deltas that arrive for an index already closed by
 * `block-end`. That last rule is a containment boundary  Ea misbehaving adapter
 * cannot grow memory without bound or corrupt a block a consumer has already
 * been told is final.
 */
export class BlockAssembler {
  private partials = new Map<number, PartialBlock>()
  private closeLedger: BlockCloseLedger | null | undefined
  /** Block indexes in FIRST-SEEN order; the stream's own ordering, not sorted. */
  private order: number[] = []
  private _usage: TokenUsage | undefined
  private _finish: FinishReason | undefined
  private _replayState: ReplayEnvelope | undefined

  /**
   * Feed one chunk into the assembly state.
   * @param chunk - the next chunk, in stream order.
   */
  push(chunk: StreamChunk): void {
    switch (chunk.type) {
      case 'block-start':
        this.startBlock(chunk)
        return
      case 'text-delta':
      case 'reasoning-delta':
        this.appendText(chunk)
        return
      case 'tool-call-delta':
        this.appendToolCall(chunk)
        return
      case 'image-delta':
        // Progressive images are presentation-only. The authoritative final
        // image arrives inside the native-tool-call `block-end`.
        return
      case 'block-end':
        this.closeBlock(chunk)
        return
      case 'usage': {
        this._usage = chunk.usage
        return
      }
      case 'usage-progress':
        return
      case 'finish': {
        this._finish = chunk.reason
        this._replayState = chunk.replayState
        return
      }
      default:
        return assertNever(chunk, 'BlockAssembler.push')
    }
  }

  private startBlock(chunk: Extract<StreamChunk, { type: 'block-start' }>): void {
    if (!this.partials.has(chunk.index)) {
      this.order.push(chunk.index)
      this.partials.set(chunk.index, {
        blockType: chunk.blockType,
        text: new TextAccumulator(),
        toolCallArguments: new TextAccumulator(),
        acceptsDelta: true,
      })
    }
  }

  private appendText(chunk: Extract<StreamChunk, { type: 'text-delta' | 'reasoning-delta' }>): void {
    const partial = this.ensure(chunk.index, chunk.type === 'text-delta' ? 'text' : 'reasoning')
    if (!partial.acceptsDelta) return
    partial.text.append(chunk.text)
    if (chunk.type === 'text-delta' && chunk.phase !== undefined) partial.textPhase = chunk.phase
    if (chunk.type === 'reasoning-delta') {
      partial.reasoningKind = mergeReasoningKind(partial, chunk.kind)
      partial.reasoningSeen = true
    }
  }

  private appendToolCall(chunk: Extract<StreamChunk, { type: 'tool-call-delta' }>): void {
    const partial = this.ensure(chunk.index, 'tool-call')
    if (!partial.acceptsDelta) return
    partial.toolCallId = chunk.id
    if (chunk.name !== undefined && chunk.name.length > 0) partial.toolCallName = chunk.name
    partial.toolCallArguments.append(chunk.argumentsDelta)
  }

  private closeBlock(chunk: Extract<StreamChunk, { type: 'block-end' }>): void {
    const partial = this.ensure(chunk.index, chunk.block.type)
    if (!partial.acceptsDelta) return
    // Reading the payload may reenter the assembler or throw.
    partial.block = chunk.block
    const ledger = this.blockCloseLedger()
    const hasBlock = partial.block !== undefined
    if (ledger === null) {
      partial.acceptsDelta = !hasBlock
      return
    }
    const disposition = ledger.commit(partial.closeSlot ?? -1, hasBlock)
    partial.acceptsDelta = disposition >= 0
    partial.closeSlot = partial.acceptsDelta ? disposition : ~disposition
  }

  private blockCloseLedger(): BlockCloseLedger | null {
    if (this.closeLedger !== undefined) return this.closeLedger
    const runtime = getPersistentRustRuntime()
    this.closeLedger = runtime === undefined ? null : new runtime.BlockCloseLedger()
    return this.closeLedger
  }

  private ensure(index: number, blockType: string): PartialBlock {
    let partial = this.partials.get(index)
    if (partial === undefined) {
      partial = {
        blockType,
        text: new TextAccumulator(),
        toolCallArguments: new TextAccumulator(),
        acceptsDelta: true,
      }
      this.partials.set(index, partial)
      this.order.push(index)
    }
    return partial
  }

  private assemble(partial: PartialBlock, index: number): ContentBlock {
    if (partial.block !== undefined) return partial.block
    switch (partial.blockType) {
      case 'text': return {
        type: 'text',
        text: partial.text.text,
        ...partial.textPhase === undefined ? {} : { phase: partial.textPhase },
      }
      case 'reasoning': return {
        type: 'reasoning',
        text: partial.text.text,
        ...partial.reasoningKind === undefined || partial.reasoningKind === 'mixed'
          ? {}
          : { kind: partial.reasoningKind },
      }
      case 'tool-call': return {
        type: 'tool-call',
        // A synthesized id keeps the result correlatable even from a provider
        // that only sent the id on a chunk we never received.
        id: partial.toolCallId ?? ToolCallId(`call-${index}`),
        name: partial.toolCallName ?? '',
        arguments: partial.toolCallArguments.text,
      }
      default:
        // An extension block type that never received its authoritative
        // `block-end`: only the adapter that invented it knows how to build one.
        throw new Error(`cannot assemble incomplete block of type "${partial.blockType}"`)
    }
  }

  /** Invariant accessor: every index in `order` has a partial. */
  private mustGet(index: number): PartialBlock {
    const partial = this.partials.get(index)
    if (partial === undefined) {
      throw new Error(`BlockAssembler invariant violated: no partial for index ${index}`)
    }
    return partial
  }

  private effectiveKind(index: number): string {
    const partial = this.mustGet(index)
    return partial.block?.type ?? partial.blockType
  }

  /**
   * The ONE keep/drop decision over all seen blocks, so emitted blocks and
   * replay metadata cannot disagree about what survived.
   *
   * Max-token truncation drops tool calls: a call cut off mid-arguments has
   * incomplete JSON, and executing it would act on arguments the model never
   * finished choosing.
   */
  private assembled(): { blocks: ContentBlock[]; replay: ReplayEnvelope | undefined } {
    const all = this.order.map(index => this.assemble(this.mustGet(index), index))
    const kept = this.finish.kind === 'max-tokens' ? retainedOnTruncation(all) : undefined
    const blocks = kept === undefined ? all : all.filter((_, position) => Boolean(kept[position]))
    const envelope = this._replayState
    if (envelope?.blocks === undefined) return { blocks, replay: envelope }
    // A per-block envelope that does not line up with the blocks it describes is
    // discarded whole: a misaligned mapping is worse than no mapping.
    if (envelope.blocks.length !== all.length) return { blocks, replay: undefined }
    return {
      blocks,
      replay: kept === undefined || blocks.length === all.length
        ? envelope
        : {
          response: envelope.response,
          blocks: envelope.blocks.filter((_, position) => Boolean(kept[position])),
        },
    }
  }

  /**
   * Assemble every block seen so far, in stream order.
   * @returns one block per seen index, minus tool calls dropped by max-token
   *   truncation. An open block assembles from its accumulated deltas.
   */
  blocks(): ContentBlock[] {
    return this.assembled().blocks
  }

  /** Whether the canonical stream contains host tool calls, including calls
   * dropped from blocks() on truncation. No incomplete arguments are parsed. */
  get hasToolCalls(): boolean {
    return this.order.some(index => this.effectiveKind(index) === 'tool-call')
  }

  /** Canonical text blocks with their original stream indexes, in first-seen
   * order. Shares first-close-wins semantics with blocks(), including ignored
   * straggler deltas and authoritative block-end replacements. */
  textBlocks(): { index: number; block: Extract<ContentBlock, { type: 'text' }>; beforeNativeCall: boolean }[] {
    // Keep the reverse scan and forward reads separate. A caller's block type
    // getter can return a different tag on each read.
    const lastNative = this.order.findLastIndex(index => this.effectiveKind(index) === 'native-tool-call')
    const blockCount = this.order.length
    const positions: number[] | undefined = lastNative < 0 ? undefined : []
    const text = this.order.flatMap((index, position) => {
      const partial = this.mustGet(index)
      if ((partial.block?.type ?? partial.blockType) !== 'text') return []
      const block = this.assemble(partial, index)
      if (block.type !== 'text') return []
      positions?.push(position)
      return [{ index, block, beforeNativeCall: false }]
    })
    if (positions === undefined || positions.length === 0) return text
    const flags = planCanonicalText(blockCount, lastNative, positions)
    text.forEach((entry, ordinal) => {
      const position = positions[ordinal] ?? -1
      entry.beforeNativeCall = flags === undefined ? position < lastNative : flags[position] === BeforeNativeCall
    })
    return text
  }

  /**
   * Assemble the prefix an INTERRUPTED stream can safely finalize: closed and
   * open text/reasoning blocks carrying non-whitespace content.
   *
   * Tool calls are omitted because interruption precedes dispatch, so keeping one
   * would oblige the caller to fabricate a result for a call that never ran.
   * @returns the kept blocks; empty when nothing usable streamed first.
   */
  interruptedBlocks(): ContentBlock[] {
    const candidates = this.order.map((index) => {
      const partial = this.mustGet(index)
      const kind = partial.block?.type ?? partial.blockType
      const block = partial.block ?? (interruptionCandidate(kind) ? this.assemble(partial, index) : undefined)
      return { kind, block }
    })
    const flags = planBlockProjection(candidates, value => value.kind, BlockProjection.Interrupted)
    return candidates.flatMap(({ block, kind }, position) => {
      const retained = flags === undefined ? interruptionCandidate(kind) : flags[position] === 1
      if (!retained || !hasInterruptedContent(block)) return []
      return [block]
    })
  }

  /** Usage from the `usage` chunk; undefined until one arrives. */
  get usage(): TokenUsage | undefined {
    return this._usage
  }

  /** Finish reason; `{ kind: 'stop' }` when the stream ended without one. */
  get finish(): FinishReason {
    return this._finish ?? { kind: 'stop' }
  }

  /**
   * Replay metadata, with per-block entries pruned in step with {@link blocks}.
   * Undefined when the envelope did not align with the emitted blocks.
   */
  get replayState(): ReplayEnvelope | undefined {
    return this.assembled().replay
  }

  /**
   * The assembled assistant message.
   * @param source - producer attribution for the message.
   * @returns a frozen assistant-role message over {@link blocks}.
   */
  message(source: MessageSource): Message {
    return createMessage({ role: 'assistant', content: this.blocks(), source })
  }
}

function retainedOnTruncation(all: readonly ContentBlock[]): Uint8Array | boolean[] {
  return planBlockProjection(all, block => block.type, BlockProjection.Truncated)
    ?? all.map(block => block.type !== 'tool-call')
}

function interruptionCandidate(kind: string): boolean {
  return kind === 'text' || kind === 'reasoning'
}

function hasInterruptedContent(block: ContentBlock | undefined): block is ContentBlock {
  return (block?.type === 'text' || block?.type === 'reasoning') && block.text.trim() !== ''
}
