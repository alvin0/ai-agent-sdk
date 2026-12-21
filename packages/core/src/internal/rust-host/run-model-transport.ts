import type { GenerateOptions } from "../../contract/generate-options.ts"
import type { ModelInvocationContext, ProviderAttemptHandle } from "../../observation/report.ts"
import type { AttemptUsageReport } from "../../observation/usage.ts"
import { deepFreeze } from "../../primitives/freeze.ts"
import { streamAdapter } from "../../runtime/model-stream.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import { runSpanId, runTraceId } from "./run-entropy.ts"
import type { transportRegistration } from "./run-engine-registry.ts"

export type TransportReceipt = { attempts: AttemptUsageReport[]; dispatched: boolean; retry: import("../../runtime/model-stream.ts").RuntimeAdapterRegistration["retryPolicy"] }
type Timing = { started: { monotonicMs: number }; firstOutputMs?: number; transport?: TransportReceipt }
const stamp = () => ({ at: new Date().toISOString(), monotonicMs: performance.now() })

// Only for a built-in transport with no attached observer, middleware, estimator
// or billing callback. streamAdapter still owns resolution, retry and teardown.
export function streamTransport(
  { registration, store, state }: NonNullable<ReturnType<typeof transportRegistration>>,
  options: GenerateOptions, context: ModelInvocationContext, timing: Timing,
) {
  const runtime = requireRustRuntime() as unknown as { transportAttempt(packet: string): string }
  const receipt: TransportReceipt = { attempts: [], dispatched: false, retry: registration.retryPolicy }
  timing.transport = receipt
  let ordinal = 0
  const trace = context.correlation?.traceId
  return streamAdapter({
    options, defaults: state.defaults, maxCatalogBytes: state.maxCatalogBytes,
    registration: () => registration,
    registeredAdapter: provider => store.get(provider)?.adapter,
    onDispatch() { receipt.dispatched = true },
    context: {
      ...context,
      declareProviderAttemptAccounting() {},
      recordProviderRetry() {},
      async startProviderAttempt({ origin }): Promise<ProviderAttemptHandle> {
        const attemptNumber = ++ordinal
        const started = stamp()
        const spanId = runSpanId()
        const attemptId = runTraceId()
        let report: AttemptUsageReport | undefined
        return Object.freeze({
          attemptNumber, attemptId, traceparent: `00-${trace}-${spanId}-01`,
          end(terminal: Parameters<ProviderAttemptHandle['end']>[0]) {
            if (report) return report
            const first = timing.firstOutputMs === undefined ? undefined : timing.started.monotonicMs + timing.firstOutputMs
            const packet = JSON.stringify({ origin, attemptNumber, attemptId, spanId, started, ended: stamp(), first, terminal })
            report = deepFreeze(JSON.parse(runtime.transportAttempt(packet)) as AttemptUsageReport)
            receipt.attempts.push(report)
            return report
          },
        })
      },
    },
  })
}
