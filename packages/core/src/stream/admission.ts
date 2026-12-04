import { getRustRuntime, type StreamAdmission as RustAdmission } from '../internal/rust-runtime/index.ts'

const Chunk = { BlockDelta: 1, BlockEnd: 2, Finish: 3 } as const
export const Admission = { Publish: 0, Suppress: 1, EventLimit: 2, ByteLimit: 3, AfterFinish: 4 } as const
const WINDOW_BYTE_RADIX = 65_536

type CoreAdmission = Pick<RustAdmission, 'check' | 'observe' | 'free'>

export class StreamAdmission {
  private readonly core: CoreAdmission
  private readonly windowed: RustAdmission | undefined
  private availableEvents = 0
  private availableBytes = 0
  private pendingEvents = 0
  private pendingBytes = 0
  private closedNumericIndex = false
  private otherIndexes: Set<unknown> | undefined

  constructor(maxEvents: number, maxBytes: number) {
    const RustStream = getRustRuntime()?.StreamAdmission
    const rust = RustStream === undefined ? undefined : new RustStream(maxEvents, maxBytes)
    this.core = rust ?? new CompatibilityAdmission(maxEvents, maxBytes)
    this.windowed = isWindowLimit(maxEvents) && isWindowLimit(maxBytes) ? rust : undefined
  }

  check(bytes: number): number {
    if (this.windowed === undefined) return this.core.check(bytes)
    if (this.availableEvents > 0 && bytes <= this.availableBytes) {
      this.availableEvents--
      this.availableBytes -= bytes
      this.pendingEvents++
      this.pendingBytes += bytes
      return Admission.Publish
    }
    const window = this.windowed.checkWindow(this.pendingEvents + 1, this.pendingBytes + bytes)
    this.pendingEvents = 0
    this.pendingBytes = 0
    if (window < 0) {
      this.availableEvents = 0
      this.availableBytes = 0
      return -window
    }
    this.availableEvents = Math.floor(window / WINDOW_BYTE_RADIX)
    this.availableBytes = window % WINDOW_BYTE_RADIX
    return Admission.Publish
  }

  isClosed(index: unknown): boolean {
    if (typeof index !== 'number' && index !== undefined) return this.otherIndexes?.has(index) === true
    // Most model rounds emit many deltas before closing any numeric block.
    return this.closedNumericIndex && this.core.observe(Chunk.BlockDelta, index) === Admission.Suppress
  }

  close(index: unknown): void {
    if (typeof index !== 'number' && index !== undefined) {
      this.otherIndexes ??= new Set()
      this.otherIndexes.add(index)
      return
    }
    this.core.observe(Chunk.BlockEnd, index)
    this.closedNumericIndex = true
  }

  finish(): void {
    this.core.observe(Chunk.Finish)
    // A later chunk must go through Rust with the buffered counts so limit
    // failures still take precedence over an after-finish failure.
    this.availableEvents = 0
  }

  dispose(): void { this.core.free?.() }
}

function isWindowLimit(limit: number): boolean {
  return Number.isSafeInteger(limit) || limit === Infinity
}

/** Compatibility path for environments where the bindings cannot load. */
class CompatibilityAdmission implements CoreAdmission {
  private readonly closed = new Set<number | undefined>()
  private events = 0
  private bytes = 0
  private finished = false

  constructor(private readonly maxEvents: number, private readonly maxBytes: number) {}

  check(bytes: number): number {
    this.events++
    this.bytes += bytes
    if (this.events > this.maxEvents) return Admission.EventLimit
    if (this.bytes > this.maxBytes) return Admission.ByteLimit
    return this.finished ? Admission.AfterFinish : Admission.Publish
  }

  observe(kind: number, index?: number): number {
    if (kind === Chunk.BlockDelta && this.closed.has(index)) return Admission.Suppress
    if (kind === Chunk.BlockEnd) this.closed.add(index)
    if (kind === Chunk.Finish) this.finished = true
    return Admission.Publish
  }
}
