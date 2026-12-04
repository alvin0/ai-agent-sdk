/** Provider-neutral deterministic context estimator used by compaction policy. */

import type { ModelToolSchema } from '../../contract/index.ts'
import type { ContentBlock, ImageDetail } from '../../message/index.ts'
import type { Message } from '../../message/index.ts'
import { encodeNativeContextUtf16, getRustRuntime, type RustRuntime } from '../../internal/rust-runtime/index.ts'
import { isDetachedMessage } from '../../message/detached.ts'
import { areUtf16Words, isUtf16Word, utf16StringFromWords } from '../../primitives/utf16.ts'
import { isStoredHistoryMessages } from '../history/project.ts'

export function estimateContextTokens(input: {
  readonly system?: string
  readonly messages: readonly Message[]
  readonly tools?: readonly ModelToolSchema[]
}): number {
  return measureContext(input)
}

type ContextEstimateInput = Parameters<typeof estimateContextTokens>[0]

export function measureContextWithEstimates(input: ContextEstimateInput, historyStart?: number): {
  total: number
  estimates: Float64Array
} {
  const estimates = new Float64Array(input.messages.length)
  return { total: measureContext(input, estimates, historyStart), estimates }
}

function measureContext(input: ContextEstimateInput, estimates?: Float64Array, historyStart?: number): number {
  const systemLength = input.system === undefined ? 0 : textLength(input.system)
  const messages = input.messages
  const runtime = getRustRuntime()
  if (runtime !== undefined && canCaptureMessages(messages, historyStart)) {
    return measureCaptured(runtime, input, { systemLength, messages, estimates })
  }
  const messageTotal = messages.reduce((total, message, index) => {
    const cost = compatibleMessageTokens(message)
    if (estimates !== undefined) estimates[index] = cost
    return total + cost
  }, 0)
  const tools = input.tools?.reduce((total, tool) => total + estimateTextTokens(safeJson(tool)) + 8, 0) ?? 0
  return Math.ceil(systemLength / 4) + messageTotal + tools + 8
}

export function estimateMessageTokens(message: Message | undefined): number {
  const runtime = getRustRuntime()
  if (message !== undefined && runtime !== undefined && isDetachedMessage(message)) {
    const words = [0, 1, 0]
    captureMessage(words, message)
    return estimateCaptured(runtime, words)[1]!
  }
  return compatibleMessageTokens(message)
}

function compatibleMessageTokens(message: Message | undefined): number {
  if (message === undefined) return 0
  return 4 + message.content.reduce((total, block) => total + estimateBlockTokens(block), 0)
}

function canCaptureMessages(messages: readonly Message[], historyStart: number | undefined): boolean {
  return isStoredHistoryMessages(messages) || (historyStart !== undefined
    && messages.slice(0, historyStart).every(isDetachedMessage))
}

type CapturedInput = {
  readonly systemLength: number
  readonly messages: readonly Message[]
  readonly estimates: Float64Array | undefined
}

const ARRAY_REDUCE = Array.prototype.reduce
const MAX_PACKED_CODE_UNITS = 1_048_576
const MAX_SPARSE_CONTEXT_WORDS = 32
const FLOAT64_CODE_UNITS = Float64Array.BYTES_PER_ELEMENT / Uint16Array.BYTES_PER_ELEMENT
const MIN_NATIVE_CONTEXT_BYTES = 65_536

function measureCaptured(runtime: RustRuntime, input: ContextEstimateInput, captured: CapturedInput): number {
  const { systemLength, messages, estimates } = captured
  const words = [systemLength, messages.length, 0]
  for (const message of messages) captureMessage(words, message)
  const opaqueToolTotal = captureSchemas(words, input.tools)
  const result = estimateCaptured(runtime, words)
  if (estimates === undefined && opaqueToolTotal === undefined) return result[0]!
  const perMessage = result.subarray(1)
  estimates?.set(perMessage)
  if (opaqueToolTotal !== undefined) {
    return Math.ceil(systemLength / 4) + perMessage.reduce((sum, cost) => sum + cost, 0) + opaqueToolTotal + 8
  }
  return result[0]!
}

function estimateCaptured(runtime: RustRuntime, words: number[]): Float64Array {
  if (runtime.estimateContextCostPacked === undefined || words.length < 48 || words.length > MAX_PACKED_CODE_UNITS) {
    return runtime.estimateContextCost(Float64Array.from(words))
  }
  if (areUtf16Words(words)) {
    return runtime.estimateContextCostPacked(utf16StringFromWords(words), false)
  }
  if (words.length * FLOAT64_CODE_UNITS > MAX_PACKED_CODE_UNITS) {
    return estimateLargeWideContext(runtime, words)
  }
  const numeric = Float64Array.from(words)
  const bytes = numeric.buffer
  const encoded = words.length * Float64Array.BYTES_PER_ELEMENT >= MIN_NATIVE_CONTEXT_BYTES
    ? encodeNativeContextUtf16(bytes) : undefined
  return runtime.estimateContextCostPacked(encoded ?? utf16StringFromWords(new Uint16Array(bytes)), true)
}

function estimateLargeWideContext(runtime: RustRuntime, words: number[]): Float64Array {
  const systemLength = words[0]!
  const messages = words[1]!
  const schemas = words[2]!
  const headerIsWide = !isUtf16Word(systemLength) || !isUtf16Word(messages) || !isUtf16Word(schemas)
  if (headerIsWide) {
    const packWithHeader = Object.getOwnPropertyDescriptor(runtime, 'estimateContextCostPackedHeader')
      ?.value as RustRuntime['estimateContextCostPackedHeader']
    if (typeof packWithHeader === 'function' && hasNarrowBody(words)) {
      return packWithHeader.call(runtime, utf16StringFromWords(words, 3), systemLength, messages, schemas)
    }
  }
  const packSparse = Object.getOwnPropertyDescriptor(runtime, 'estimateContextCostPackedSparse')
    ?.value as RustRuntime['estimateContextCostPackedSparse']
  if (typeof packSparse === 'function') {
    const body = packedSparseBody(words)
    if (body !== undefined) return packSparse.call(runtime, body, systemLength, messages, schemas)
  }
  return runtime.estimateContextCost(Float64Array.from(words))
}

/** Prefix a narrow body with the positions and exact Float64 bits of sparse wide operands. */
function packedSparseBody(words: number[]): string | undefined {
  const offsets = [0]
  const values: number[] = []
  for (let index = 3; index < words.length; index++) {
    const word = words[index]!
    if (isUtf16Word(word)) continue
    if (values.length === MAX_SPARSE_CONTEXT_WORDS) return undefined
    const offset = index - 3
    offsets.push(offset & 0xffff, offset >>> 16)
    values.push(word)
  }
  if (values.length === 0) return undefined
  const wide = new Uint16Array(Float64Array.from(values).buffer)
  if (words.length - 3 + offsets.length + wide.length > MAX_PACKED_CODE_UNITS) return undefined
  offsets[0] = values.length
  return utf16StringFromWords(offsets) + utf16StringFromWords(wide) + utf16StringFromWords(words, 3)
}

function hasNarrowBody(words: number[]): boolean {
  for (let index = 3; index < words.length; index++) {
    if (!isUtf16Word(words[index]!)) return false
  }
  return true
}

function captureSchemas(words: number[], tools: readonly ModelToolSchema[] | undefined): number | undefined {
  if (tools == null) return undefined
  const reduce = tools.reduce
  if (reduce !== ARRAY_REDUCE) {
    return Reflect.apply(reduce, tools, [(total: number, tool: ModelToolSchema) =>
      total + estimateTextTokens(safeJson(tool)) + 8, 0]) ?? 0
  }
  const previousLength = words.length
  Reflect.apply(reduce, tools, [(_: number, tool: ModelToolSchema) => {
    words.push(safeJson(tool).length)
    return 0
  }, 0])
  words[2] = words.length - previousLength
  return undefined
}

function captureMessage(words: number[], message: Message): void {
  captureBlocks(words, message.content)
  words.push(2)
}

function captureBlocks(words: number[], blocks: readonly ContentBlock[]): void {
  const reduce = blocks.reduce
  if (reduce === ARRAY_REDUCE && Array.isArray(blocks)) {
    const length = blocks.length
    for (let index = 0; index < length; index++) {
      if (index in blocks) captureBlock(words, blocks[index]!)
    }
    return
  }
  Reflect.apply(reduce, blocks, [(_: number, block: ContentBlock) => {
    captureBlock(words, block)
    return 0
  }, 0])
}

function captureBlock(words: number[], block: ContentBlock): void {
  switch (block.type) {
    case 'text': words.push(3, textLength(block.text)); return
    case 'reasoning': words.push(4, textLength(block.text), safeJson(block.providerState).length); return
    case 'image': captureImage(words, block.detail); return
    case 'document': {
      const pages = block.pages
      words.push(6, typeof pages === 'number' ? pages : 0)
      return
    }
    case 'tool-call': words.push(7, textLength(block.name), textLength(block.arguments)); return
    case 'tool-result': words.push(1); captureBlocks(words, block.content); words.push(2); return
    case 'native-tool-call': words.push(8, safeJson(block).length); return
    default: words.push(9, safeJson(block).length)
  }
}

function captureImage(words: number[], detail: ImageDetail | undefined): void {
  switch (detail ?? 'auto') {
    case 'low': words.push(5, 0); return
    case 'auto':
    case 'high': words.push(5, 1); return
    case 'original': words.push(5, 2); return
    default: words.push(10, estimateImageTokens(detail))
  }
}

function textLength(text: string): number {
  return text.length / 1
}

export function estimateBlockTokens(block: ContentBlock): number {
  switch (block.type) {
    case 'text': return estimateTextTokens(block.text) + 2
    case 'reasoning': return estimateTextTokens(block.text) + estimateTextTokens(safeJson(block.providerState)) + 2
    case 'image': return estimateImageTokens(block.detail)
    case 'document': return estimateDocumentTokens(block.pages)
    case 'tool-call': return estimateTextTokens(block.name) + estimateTextTokens(block.arguments) + 8
    case 'tool-result': return block.content.reduce((total, child) => total + estimateBlockTokens(child), 8)
    case 'native-tool-call': return estimateTextTokens(safeJson(block)) + 8
    default: return estimateTextTokens(safeJson(block)) + 4
  }
}

/*
 * How providers actually price attached content, and why none of it involves
 * payload size.
 *
 * An image costs by PIXEL AREA and a PDF costs by PAGE COUNT:
 *   - OpenAI covers an image with 32x32 patches and bills
 *     `ceil(w/32) * ceil(h/32)` patches times a model multiplier (1.2 on current
 *     models), after first resizing the image into the selected detail level's
 *     patch budget.
 *   - Anthropic bills an image at roughly `(w * h) / 750`, and a PDF at 1,500 to
 *     3,000 tokens per page — extracted text plus a rendered image of the page.
 *   - Gemini tiles an image at 258 tokens per 768x768 tile, and averages about 258
 *     tokens per PDF page.
 *
 * Base64 length is not a usable proxy for either, and not merely an imprecise one:
 * a 5 KB PDF can hold fifty pages of text while a 5 MB PDF can hold two scanned
 * ones, so bytes bound the true cost in NEITHER direction. The same holds for
 * images, where a small JPEG can carry far more pixels than a large PNG.
 *
 * So the estimate is built from the sizing facts a block actually carries, and the
 * residual unknown is resolved to the provider-documented UPPER bound. That bias
 * is deliberate and follows from the only consumer being compaction policy:
 * over-estimating compacts earlier than strictly necessary and costs some
 * history, while under-estimating overflows the real context window and fails the
 * request outright.
 */

/**
 * Patch budget each detail level resizes into, from OpenAI's published sizing
 * table. A block carries `detail` but never pixel dimensions, so the budget — the
 * most an image at that level can cost — stands in for the unknown area.
 */
const IMAGE_PATCH_BUDGET: Record<ImageDetail, number> = {
  // `low` fits the image inside a 512x512 box, which is 16x16 patches.
  low: 256,
  high: 2_500,
  // `auto` resolves to high-detail sizing on current models.
  auto: 2_500,
  original: 10_000,
}

/** Per-patch multiplier applied by current vision models. */
const IMAGE_TOKEN_MULTIPLIER = 1.2

/**
 * Upper end of Anthropic's documented per-page PDF cost.
 *
 * The highest of the three providers, so it bounds all of them. Measured against
 * a real 72-page PDF: OpenAI billed 214,019 input tokens (~2,970 per page, within
 * 1% of this constant) and Gemini billed 38,350 (~533 per page).
 */
const TOKENS_PER_DOCUMENT_PAGE = 3_000

/**
 * Pages assumed for a document that did not declare a count.
 *
 * A deliberate assumption, not a measurement: nothing on the block can reveal the
 * page count, and parsing the file to find it does not belong in an estimator.
 *
 * Be aware of the consequence, which is measured rather than theoretical: the
 * 72-page sample above really costs ~214k tokens, so this default under-states it
 * by roughly 9x. Any caller that can know the count should set
 * {@link DocumentBlock.pages}; with it, the estimate above came within 1% of the
 * figure the provider actually billed.
 */
const ASSUMED_DOCUMENT_PAGES = 8

function estimateImageTokens(detail: ImageDetail | undefined): number {
  return Math.ceil(IMAGE_PATCH_BUDGET[detail ?? 'auto'] * IMAGE_TOKEN_MULTIPLIER)
}

function estimateDocumentTokens(pages: number | undefined): number {
  const count = pages !== undefined && Number.isSafeInteger(pages) && pages > 0
    ? pages
    : ASSUMED_DOCUMENT_PAGES
  return count * TOKENS_PER_DOCUMENT_PAGE
}

function estimateTextTokens(text: string): number { return Math.ceil(text.length / 4) }
function safeJson(value: unknown): string {
  try { return JSON.stringify(value) ?? '' } catch { return String(value) }
}
