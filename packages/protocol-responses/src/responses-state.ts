import { getPersistentWireRuntime } from './internal/rust-runtime.ts'
import type { ResponsesStreamState } from './internal/response-wire-contract.ts'

export const ItemKindCode = { text: 0, reasoning: 1, 'tool-call': 2, 'native-tool-call': 3 } as const
export const Completion = { ToolCalls: 1, RecoverJson: 2 } as const
export const ReasoningPart = { Summary: 1, Content: 2, Supplied: 4, Changed: 8 } as const
export const ReasoningSource = { Raw: 0, Summary: 1, Deltas: 2 } as const

export function createResponsesStreamState(jsonOutput: boolean): ResponsesStreamState {
  const RustState = getPersistentWireRuntime()?.ResponsesStream
  return RustState === undefined ? new CompatibilityStream(jsonOutput) : new RustState(jsonOutput)
}

interface ReasoningState {
  summaryPart: boolean
  contentPart: boolean
  kinds: number
}

/** Compatibility for hosts where the protocol binding cannot load. */
class CompatibilityStream implements ResponsesStreamState {
  private readonly items: ReasoningState[] = []
  private sawToolCall = false
  private sawText = false

  constructor(private readonly jsonOutput: boolean) {}

  open(kind: number): number {
    const index = this.items.length
    this.items.push({ summaryPart: false, contentPart: false, kinds: 0 })
    if (kind === ItemKindCode['tool-call']) this.sawToolCall = true
    return index
  }

  recoverText(): number { return this.open(ItemKindCode.text) }

  reasoningDelta(index: number, flags: number): boolean {
    const item = this.item(index)
    const kind = flags & (ReasoningPart.Summary | ReasoningPart.Content)
    const hasPart = (flags & ReasoningPart.Supplied) !== 0
    const changed = (flags & ReasoningPart.Changed) !== 0
    const previous = kind === ReasoningPart.Summary ? item.summaryPart : item.contentPart
    if (kind === ReasoningPart.Summary) item.summaryPart = hasPart
    else if (hasPart) item.contentPart = true
    item.kinds |= kind
    return previous && hasPart && changed
  }

  reasoningDone(index: number, flags: number): number {
    if ((flags & 1) !== 0) return ReasoningSource.Summary | (ReasoningPart.Summary << 2)
    const kinds = this.item(index).kinds
    const source = (flags & 2) !== 0 ? ReasoningSource.Deltas : ReasoningSource.Raw
    const label = kinds === 3 ? 0 : kinds || ((flags & 4) !== 0 ? ReasoningPart.Content : 0)
    return source | (label << 2)
  }

  finishText(nonempty: boolean): void { this.sawText ||= nonempty }

  complete(): number {
    const recover = this.jsonOutput && !this.sawText && !this.sawToolCall
    return (this.sawToolCall ? Completion.ToolCalls : 0) | (recover ? Completion.RecoverJson : 0)
  }

  private item(index: number): ReasoningState {
    const item = this.items[index]
    if (item === undefined) throw new Error(`unknown Responses output item index ${index}`)
    return item
  }
}
