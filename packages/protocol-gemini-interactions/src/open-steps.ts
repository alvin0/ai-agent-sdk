import { getPersistentWireRuntime, type WireRuntime } from './internal/rust-runtime.ts'
import type { OpenStep } from './stream-step.ts'
import { FINISH } from './wire-actions.ts'

type StreamDriver = InstanceType<WireRuntime['GeminiStream']>

export function createStepRoutes(): StepRoutes {
  const Driver = getPersistentWireRuntime()?.GeminiStream
  return new StepRoutes(Driver === undefined ? undefined : new Driver())
}

class StepRoutes {
  private readonly open = new Map<unknown, OpenStep>()
  private index = 0
  private sawToolCall = false

  constructor(private readonly driver: StreamDriver | undefined) {}

  get(key: unknown): OpenStep | undefined { return this.open.get(key) }

  set(key: unknown, step: OpenStep): void {
    this.open.set(key, step)
    if (step.kind !== 'tool-call') return
    if (this.driver === undefined) this.sawToolCall = true
    else this.driver.observeToolCall()
  }

  delete(key: unknown): void { this.open.delete(key) }
  values(): Iterable<OpenStep> { return this.open.values() }
  nextIndex(): number { return this.driver?.nextIndex() ?? this.index++ }

  finish(status: unknown): number {
    if (this.driver !== undefined) return this.driver.finish(typeof status === 'string' ? status : '')
    if (status === 'failed') return FINISH.failed
    if (status === 'cancelled') return FINISH.cancelled
    if (status === 'requires_action' || this.sawToolCall) return FINISH.toolCalls
    if (status === 'incomplete' || status === 'budget_exceeded') return FINISH.maxTokens
    return FINISH.stop
  }

  free(): void { this.driver?.free?.() }
}
