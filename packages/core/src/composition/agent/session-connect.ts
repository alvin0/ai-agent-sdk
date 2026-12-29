import type { RuntimeSessionRunHandle } from '../../internal/rust-host/agent-session-runtime-binding.ts'
import type { JsonValue } from '../../primitives/index.ts'
import type { RuntimeAgentHost } from './session-host.ts'
import { consumeRunEvents } from '../../internal/rust-host/run-event-listener.ts'
import { codeOf, diagnosticCause, runtimeReport, runtimeResult } from './session-results.ts'

type Lease = ReturnType<RuntimeAgentHost['operations']['acquire']>
type Active = {
  host: RuntimeAgentHost
  legacy: RuntimeSessionRunHandle
  lease: Lease
  output: { value?: JsonValue }
  turns: number
  finish(): void
}

const ignore = () => undefined

/** Keep the final event under the operation lease until its iterator can publish usage. */
export function connectRun({ host, legacy, lease, output, turns, finish }: Active) {
  const signal = lease.signal
  const cancel = legacy.abort.bind(legacy)
  const abort = () => cancel(diagnosticCause(signal.reason))
  signal.addEventListener('abort', abort, { once: true })
  if (signal.aborted) abort()

  const sealed = lease.whenSealed
  void sealed.then(legacy.seal.bind(legacy)).catch(ignore)
  const report = runtimeReport(host, legacy.report, legacy.toolSourceSnapshots, signal)
  const internal = runtimeResult(legacy.result, report, () => output.value)
  const events = Promise.race([legacy.eventsSettled, sealed])
  let pending = Promise.allSettled([events, internal, report])
  for (let i = 0; i < turns; i++) pending = pending.then()
  const released = pending.then(() => {
    signal.removeEventListener('abort', abort)
    lease.settle()
    finish()
  })
  const result = released.then(() => internal)
  void result.catch(ignore)
  void report.catch(ignore)
  return { result, report }
}

type Listener = Parameters<typeof consumeRunEvents>

/** Only the observer rejection can supersede the run result. */
export async function consumeRuntimeRun(handle: Listener[0], options: Listener[1], plan: NonNullable<Listener[2]>) {
  try { await consumeRunEvents(handle, options, plan) }
  catch (error) {
    if (codeOf(error) === plan.code) throw error
  }
  return await handle.result
}
