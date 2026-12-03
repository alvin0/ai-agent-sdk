import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import type { OutputSchemaValidator } from '../../internal/rust-runtime/index.ts'

export type OutputSchemaVerdict = 'valid' | 'invalid' | 'unsupported'
const BATCH_SIZE = 192
const EMPTY = new Float64Array()
const Constraint = { Minimum: 0, Maximum: 1, Satisfied: 2 } as const

export function createOutputValidation(): OutputValidation | undefined {
  const RustValidator = getRustRuntime()?.OutputSchemaValidator
  return RustValidator === undefined ? undefined : new OutputValidation(new RustValidator())
}

/** Batches only scalar constraints. Property access and enum equality stay in the host. */
export class OutputValidation {
  readonly visitLimit: number
  private buffer: Float64Array | undefined
  private count = 0

  constructor(private readonly core: OutputSchemaValidator) {
    this.visitLimit = core.visitLimit()
  }

  minimum(value: number, bound: number): void { this.record(Constraint.Minimum, value, bound) }

  maximum(value: number, bound: number): void { this.record(Constraint.Maximum, value, bound) }

  verdict(valid: boolean, visits: number): OutputSchemaVerdict {
    if (!valid) this.record(Constraint.Satisfied, 0, 0)
    const remaining = this.buffer?.subarray(0, this.count) ?? EMPTY
    this.core.observe(remaining, visits)
    const verdict = this.core.verdict()
    if (verdict === 0) return 'valid'
    if (verdict === 1) return 'invalid'
    return 'unsupported'
  }

  dispose(): void { this.core.free?.() }

  private record(kind: number, left: number, right: number): void {
    const buffer = this.buffer ??= new Float64Array(BATCH_SIZE)
    buffer[this.count++] = kind
    buffer[this.count++] = left
    buffer[this.count++] = right
    if (this.count === buffer.length) {
      this.core.observe(buffer, 0)
      this.count = 0
    }
  }
}
