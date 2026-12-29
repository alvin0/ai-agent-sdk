import { ReadFacts as Fact } from "./run-guard-limits.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import type { ModelCallReport, ModelInvocationContext } from "../../observation/report.ts"
import { observationScope, type ProviderScope } from "./run-observation-effects.ts"
import type { ModelPort, ModelOptions } from "./run-engine-model.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import { effectReceipt } from "./run-effect-binding.ts"
import { disposeModel, runStamp, type ReadPort, type OpenStream, type Stamp, type Timing,
  type ModelTiming, type ModelCompletion } from "./run-model-io.ts"

type Observed = { lease: ReturnType<typeof observationScope>; scope: ProviderScope }
type Report = ModelCallReport
type Accounting = NonNullable<ModelOptions<RunCapabilities>[1]>
type Publication = OpenStream["publication"]
type Task = Parameters<ReadPort["acceptRead"]>[0]
type Reply = NonNullable<Task["reply"]>
type Run = ReadPort & Pick<ModelPort, "close" | "invocationContextForProvider" | "beginObservationScope"
  | "takeObservationReceipt" | "reports"> & {
  host: object
  signal: AbortSignal
  direct: RunCapabilities | undefined
  record: Accounting | undefined
  context: ModelInvocationContext | undefined
  observed: Observed | undefined
  accountingStop: ModelPort["accountingStop"]
  timing: ModelTiming | undefined
  report: Report | undefined
  account(report: Report, request: GenerateOptions): Report | Promise<Report>
  finishReport(publication: Publication, report: Report | undefined, ended?: Stamp): Promise<Report> | undefined
  dispatchFailure(id: number, timing: Timing, error: unknown, chunks?: Reply["chunks"]): ModelCompletion
}

function bindContext(run: Run) {
  run.invocationContextForProvider = () => {
    if (!run.observed) return run.context
    const { scope, lease } = run.observed
    const observation = run.direct?.observation
    return { ...run.context, ...observation !== undefined && { observation },
      correlation: scope.correlation, scope: lease.scope }
  }
  run.beginObservationScope = scope => {
    if (run.observed) throw new Error("An observation sequence is already borrowed")
    run.observed = { scope, lease: observationScope(scope.lease.nextSequence, scope.monotonicOrigin) }
  }
  run.takeObservationReceipt = () => {
    const entry = run.observed
    run.observed = undefined
    if (entry) return { id: entry.scope.lease.id, nextSequence: entry.lease.close() }
    return undefined
  }
}

function bindAccount(run: Run) {
  function remember(report: Report) {
    run.reports.push(report)
    return report
  }
  run.account = (report, request) => {
    if (run.record === undefined) return remember(report)
    return run.record(report, request).then(decision => {
      run.accountingStop = effectReceipt("accountingStop", !!decision?.usageRequired, !!decision?.usageUnavailable)
      return remember(decision?.report ?? report)
    })
  }
  run.finishReport = (publication, report, ended) => {
    if (report === undefined || publication.kind !== "registry") {
      run.timing = { ...publication.timing, ended: ended ?? runStamp() }
    } else {
      const value = run.account(report, publication.request)
      if (value instanceof Promise) return value
      run.report = value
    }
    return undefined
  }
}

const endings = new Map<number, string>()
function ending(run: Run, { active, reply }: Task) {
  const bits = (active !== undefined ? Fact.active : 0) | (active === run.stream ? Fact.current : 0)
    | (active?.publication.kind === "registry" ? Fact.registry : 0) | (reply?.error !== undefined ? Fact.failed : 0)
  let plan = endings.get(bits)
  if (!plan) {
    plan = effectReceipt<string>("modelEnd", bits)
    endings.set(bits, plan)
  }
  return plan
}

function record(run: Run, task: Task, report?: Report) {
  const pending = run.finishReport(task.active!.publication, report)
  if (pending) Object.assign(task, { next: "record", pending })
}

function end(run: Run, task: Task) {
  const plan = ending(run, task)
  if (plan === "missing") throw new Error("No model stream is open")
  if (plan === "detached") throw run.signal.reason ?? new Error("Model stream closed")
  const { id } = task
  const active = task.active!
  const { chunks, eof, error } = task.reply!
  if (plan === "retain") throw error!.reason
  if (plan === "fail") {
    active.dispose()
    task.completion = run.dispatchFailure(id, active.publication.timing, error!.reason, chunks)
    return
  }
  task.completion = { kind: "model", id, chunks, eof }
  run.stream = undefined
  active.dispose()
  if (plan === "report" && active.publication.kind === "registry") {
    Object.assign(task, { next: "report", pending: active.publication.handle.report })
  } else record(run, task)
}

export function bindModelReceipts(value: object) {
  const run = value as Run
  bindContext(run)
  bindAccount(run)
  run.close = () => {
    const active = run.stream
    run.stream = undefined
    return disposeModel(active, run.signal)
  }
  run.dispatchFailure = (id, timing, error, chunks = []) => {
    run.stream = undefined
    run.timing = { ...timing, ended: runStamp() }
    return effectReceipt("modelOutcome", "failure", { id, chunks, signal: run.signal, error }, run.host)
  }
  run.acceptRead = (task, value) => {
    const { next } = task
    if (next === undefined) return end(run, task)
    task.next = undefined
    if (next === "record") run.report = value as Report
    else record(run, task, value as Report)
  }
}
