import { getRustRuntime, type StreamAdmission as RustAdmission } from '../internal/rust-runtime/index.ts'

const Chunk = { BlockDelta: 1, BlockEnd: 2, Finish: 3 } as const
export const Admission = { Publish: 0, Suppress: 1, EventLimit: 2, ByteLimit: 3, AfterFinish: 4 } as const

type CoreAdmission = Pick<RustAdmission, 'check' | 'observe' | 'free'>

export class StreamAdmission {
  private readonly core: CoreAdmission
  private closedNumericIndex = false
  private otherIndexes: Set<unknown> | undefined

  constructor(maxEvents: number, maxBytes: number) {
    const RustStream = getRustRuntime()?.StreamAdmission
    this.core = RustStream === undefined
      ? new CompatibilityAdmission(maxEvents, maxBytes)
      : new RustStream(maxEvents, maxBytes)
  }

  check(bytes: number): number { return this.core.check(bytes) }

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

  finish(): void { this.core.observe(Chunk.Finish) }

  dispose(): void { this.core.free?.() }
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
