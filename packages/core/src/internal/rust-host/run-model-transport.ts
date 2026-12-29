import type { EndProviderAttemptInput, ModelInvocationContext, StartProviderAttemptInput,
  ProviderAttemptHandle } from "../../observation/report.ts"
import type { AttemptUsageReport } from "../../observation/usage.ts"
import { deepFreeze } from "../../primitives/freeze.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import { streamAdapter } from "../../runtime/model-stream.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { runSpanId, runTraceId } from "./run-entropy.ts"
import { runStamp, type Timing } from "./run-model-io.ts"
import type { transportRegistration } from "./run-engine-registry.ts"

type Transport = NonNullable<ReturnType<typeof transportRegistration>>
type Receipt = NonNullable<Timing["transport"]>
type Runtime = ReturnType<typeof requireRustRuntime> & { transportAttempt(packet: string): string }

function providerAttempts(timing: Timing, trace: string | undefined, receipt: Receipt, runtime: Runtime) {
  let ordinal = 0
  function create(input: StartProviderAttemptInput): ProviderAttemptHandle {
    const origin = input.origin
    const attemptNumber = ++ordinal
    const started = runStamp()
    const spanId = runSpanId()
    const attemptId = runTraceId()
    const row = { origin, attemptNumber, attemptId, spanId, started }
    const slot = receipt.open.push(row) - 1
    let report: AttemptUsageReport | undefined
    // A method keeps its public name even in a minified bundle.
    return Object.freeze({
      attemptNumber, attemptId, traceparent: `00-${trace}-${spanId}-01`,
      end(terminal: EndProviderAttemptInput) {
        if (report) return report
        const first = timing.firstOutputMs === undefined ? undefined
          : timing.started.monotonicMs + timing.firstOutputMs
        const packet = JSON.stringify({ ...row, ended: runStamp(), first, terminal })
        report = deepFreeze(JSON.parse(runtime.transportAttempt(packet)) as AttemptUsageReport)
        receipt.open[slot] = null
        receipt.attempts.push(report)
        return report
      },
    })
  }
  return {
    declareProviderAttemptAccounting() { receipt.declared = true },
    recordProviderRetry() {},
    startProviderAttempt(input: StartProviderAttemptInput) {
      try { return Promise.resolve(create(input)) }
      catch (error) { return Promise.reject(error) }
    },
  }
}

export function adapterAttempts(timing: Timing, trace: string | undefined) {
  const receipt = { attempts: [], open: [], dispatched: true, declared: false }
  timing.transport = receipt
  return providerAttempts(timing, trace, receipt, requireRustRuntime() as Runtime)
}

export function streamTransport(binding: Transport, options: GenerateOptions,
  context: ModelInvocationContext, timing: Timing) {
  const { registration, store, state } = binding
  const runtime = requireRustRuntime() as Runtime
  const receipt: Receipt = { attempts: [], open: [], dispatched: false, declared: false,
    retry: registration.retryPolicy }
  timing.transport = receipt
  const trace = context.correlation?.traceId
  const { defaults, maxCatalogBytes } = state
  const callbacks = { ...context, ...providerAttempts(timing, trace, receipt, runtime) }
  return streamAdapter({ options, defaults, maxCatalogBytes,
    registration: () => registration,
    registeredAdapter: provider => store.get(provider)?.adapter,
    onDispatch() { receipt.dispatched = true },
    context: callbacks,
  })
}
