import { getPersistentWireRuntime, type WireRuntime } from './internal/rust-runtime.ts'
import type { OpenStep } from './stream-step.ts'
import { FINISH } from './wire-actions.ts'

type StreamDriver = InstanceType<WireRuntime['GeminiStream']>

interface StepRoutes {
  get(key: unknown): OpenStep | undefined
  set(key: unknown, step: OpenStep): void
  delete(key: unknown, step: OpenStep): void
  values(): Iterable<OpenStep>
  nextIndex(): number
  finish(status: unknown): number
  free?(): void
}

export function createStepRoutes(): StepRoutes {
  const Driver = getPersistentWireRuntime()?.GeminiStream
  return Driver === undefined ? new CompatibilityStepRoutes() : new RustStepRoutes(new Driver())
}

class RustStepRoutes implements StepRoutes {
  private readonly steps = new Map<number, OpenStep>()
  private readonly opaque = new Map<unknown, number>()

  constructor(private readonly driver: StreamDriver) {}

  get(key: unknown): OpenStep | undefined {
    if (typeof key === 'number') return this.steps.get(this.driver.getNumber(key))
    const handle = this.opaque.get(key)
    return handle === undefined ? undefined : this.steps.get(this.driver.getOther(handle))
  }

  set(key: unknown, step: OpenStep): void {
    if (typeof key === 'number') this.driver.openNumber(key, step.index)
    else {
      // The SDK index is unique even for malformed, nonnumeric provider keys.
      this.opaque.set(key, step.index)
      this.driver.openOther(step.index, step.index)
    }
    this.steps.set(step.index, step)
    if (step.kind === 'tool-call') this.driver.observeToolCall()
  }

  delete(key: unknown, step: OpenStep): void {
    if (typeof key === 'number') this.driver.closeNumber(key)
    else {
      this.driver.closeOther(step.index)
      this.opaque.delete(key)
    }
    this.steps.delete(step.index)
  }

  values(): Iterable<OpenStep> { return this.steps.values() }
  nextIndex(): number { return this.driver.nextIndex() }
  finish(status: unknown): number { return this.driver.finish(typeof status === 'string' ? status : '') }
  free(): void { this.driver.free?.() }
}

class CompatibilityStepRoutes implements StepRoutes {
  private readonly open = new Map<unknown, OpenStep>()
  private index = 0
  private sawToolCall = false

  get(key: unknown): OpenStep | undefined { return this.open.get(key) }

  set(key: unknown, step: OpenStep): void {
    this.open.set(key, step)
    if (step.kind === 'tool-call') this.sawToolCall = true
  }

  delete(key: unknown): void { this.open.delete(key) }
  values(): Iterable<OpenStep> { return this.open.values() }
  nextIndex(): number { return this.index++ }

  finish(status: unknown): number {
    if (status === 'failed') return FINISH.failed
    if (status === 'cancelled') return FINISH.cancelled
    if (status === 'requires_action' || this.sawToolCall) return FINISH.toolCalls
    if (status === 'incomplete' || status === 'budget_exceeded') return FINISH.maxTokens
    return FINISH.stop
  }
}
