import { AgentSdkError } from '../../errors/index.ts'
import { utf8ByteLength } from '../../primitives/utf8.ts'
import { OBSERVATION_ERROR_CODES } from '../../observation/index.ts'

interface BufferedValue<T> { readonly value: T; readonly bytes: number }

/** Single-consumer, non-blocking producer buffer for public run events. */
export class RunEventBuffer<T> {
  private readonly values: Array<BufferedValue<T> | undefined> = []
  private head = 0
  private readonly waiters: Array<() => void> = []
  private bytes = 0
  private closed = false
  private stopped = false
  private failure: unknown
  private readonly maxEvents: number
  private readonly maxBytes: number

  constructor(maxEvents = 100_000, maxBytes = 16 * 1024 * 1024) {
    this.maxEvents = positiveLimit(maxEvents, 'maxEvents')
    this.maxBytes = positiveLimit(maxBytes, 'maxBytes')
  }

  push(value: T): void {
    if (this.stopped) return
    if (this.closed) throw new Error('run event buffer is closed')
    const bytes = serializedBytes(value)
    if (this.values.length - this.head >= this.maxEvents || this.bytes + bytes > this.maxBytes) {
      throw new AgentSdkError(
        'public run event buffer exceeded its resource limit',
        OBSERVATION_ERROR_CODES.LEDGER_LIMIT_EXCEEDED,
      )
    }
    this.values.push({ value, bytes })
    this.bytes += bytes
    this.notify()
  }

  close(): void {
    this.closed = true
    this.notify()
  }

  fail(error: unknown): void {
    this.failure = error
    this.closed = true
    this.notify()
  }

  stop(): void {
    this.stopped = true
    this.closed = true
    this.values.length = 0
    this.head = 0
    this.bytes = 0
    this.notify()
  }

  async take(): Promise<IteratorResult<T>> {
    while (true) {
      const item = this.values[this.head]
      if (item !== undefined) {
        this.values[this.head] = undefined
        this.head++
        if (this.head === this.values.length) {
          this.values.length = 0
          this.head = 0
        } else if (this.head >= 1024 && this.head * 2 >= this.values.length) {
          this.values.splice(0, this.head)
          this.head = 0
        }
        this.bytes -= item.bytes
        return { done: false, value: item.value }
      }
      if (this.failure !== undefined) throw this.failure
      if (this.closed) return { done: true, value: undefined }
      await new Promise<void>(resolve => this.waiters.push(resolve))
    }
  }

  private notify(): void {
    if (this.waiters.length <= 1) {
      this.waiters.pop()?.()
      return
    }
    const waiters = this.waiters.splice(0)
    for (const resolve of waiters) resolve()
  }
}

function positiveLimit(value: number, name: string): number {
  if (!Number.isSafeInteger(value) || value < 1) throw new RangeError(`${name} must be a positive safe integer`)
  return value
}

function serializedBytes(value: unknown): number {
  try {
    const serialized = JSON.stringify(value)
    return serialized === undefined ? 0 : utf8ByteLength(serialized)
  } catch {
    throw new AgentSdkError(
      'public run event is not lossless JSON',
      OBSERVATION_ERROR_CODES.LEDGER_LIMIT_EXCEEDED,
    )
  }
}
