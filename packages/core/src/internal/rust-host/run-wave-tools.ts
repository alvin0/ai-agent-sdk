import { SlotGrant as slotCode, SlotFacts as Fact } from "./run-guard-limits.ts"
import type { OpenRun } from "./run-effect-ports.ts"
import type { Completion, ToolSettlement } from "./run-protocol.ts"
import type { Outcome } from "./run-tool-handles.ts"
import { resumeHost } from "./host-executor.ts"
import { settlesNow } from "./run-host-wait.ts"
import { settleTools } from "./run-effect-lifetime.ts"
import { toolContract } from "./tool-host-contract.ts"
import { slotGrant } from "./run-wave-grants.ts"

type Ticket = { id: number; cut?: true }
type Reply = Completion | Promise<Completion>
type Labels = { consumerStopped: string; invalidSlot: string; programDone: string }
const labels = () => toolContract() as ReturnType<typeof toolContract> & Labels
const fatal = (outcome: Outcome) => outcome.kind === "fault" && outcome.disposition === "fatal"

function scoped(run: OpenRun, command: number, reason: () => unknown) {
  const { scopeHandle: scope, inFlightTools: work, signal } = run.leases
  const flags = (work.size ? Fact.pending : 0) | (scope ? Fact.scoped : 0)
    | (scope?.signal.aborted ? Fact.aborted : 0)
  const grant = slotGrant(flags | command)
  if (grant & slotCode.cancel) scope!.controller.abort(reason())
  return grant & slotCode.drain ? settleTools(work, scope?.signal ?? signal, run.batchTeardown!) : undefined
}

function cleanup(run: OpenRun) {
  run.batchTeardown ??= run.teardown()
  return scoped(run, Fact.cleanup, () => run.errors.at(-1))
}

function dispose(run: OpenRun) {
  run.batchTeardown ??= run.teardown()
  const scope = run.leases.scope()
  if (!scope) return
  const grant = slotGrant(Fact.cleanup | Fact.scoped | (scope.signal.aborted ? Fact.aborted : 0))
  if (grant & slotCode.close) scope.controller.abort(new Error(labels().consumerStopped))
  scope.dispose()
}

function closeProgram(run: OpenRun, slot: number) {
  const { programs, signal } = run.leases
  const close = programs?.closes.get(slot) as ((reason: unknown) => unknown) | undefined
  if (!close) return
  programs!.closes.delete(slot)
  programs!.deadlines.delete(slot)
  return close(signal.reason ?? new Error(labels().programDone))
}

function remember(run: OpenRun, slot: number, outcome: Outcome) {
  const { leases } = run
  closeProgram(run, slot)
  if (outcome.kind === "returned") {
    const id = leases.current(slot)
    if (id != null) leases.capability(id).reviewResult = outcome.result
  } else if (outcome.kind === "result") {
    const { meta } = outcome.result
    if (meta === undefined) return
    const id = leases.current(slot)
    if (id != null) leases.capability(id).metadata = meta
  }
}

class Batch {
  private at = 0
  private ending: boolean
  private readonly results: ToolSettlement[] = []
  constructor(private run: OpenRun, private effect: Ticket, private slots: number[]) {
    this.ending = !!effect.cut
  }

  start(): Reply {
    const { run } = this
    run.batchTeardown ??= run.teardown()
    if (!this.ending) return this.join()
    scoped(run, Fact.cut, () => run.errors.at(-1))
    return resumeHost(cleanup(run), () => this.join())
  }

  private finish(): Completion {
    return { kind: "toolsSettled", id: this.effect.id, results: this.results }
  }

  private grant(facts: number) {
    return slotGrant(facts | (!this.at ? Fact.first : 0) | (this.ending ? Fact.ending : 0))
  }

  private join(): Reply {
    const { started } = this.run.leases
    for (;;) {
      const slot = this.slots[this.at]
      if (slot === undefined) return this.finish()
      const task = started.get(slot)
      if (task === undefined) throw new Error(labels().invalidSlot)
      if (task instanceof Promise) return this.later(task)
      const grant = this.grant(fatal(task) ? Fact.fatal : 0)
      if (grant & slotCode.defer) return this.finish()
      const done = this.keep(slot, task, grant)
      if (done instanceof Promise) return done.then(() => this.join())
    }
  }

  private later(task: Promise<Outcome>): Promise<Completion> {
    const took = (outcome: Outcome) => {
      const slot = this.slots[this.at]!
      const grant = this.grant(fatal(outcome) ? Fact.fatal : 0)
      if (grant & slotCode.defer) {
        this.run.leases.started.set(slot, outcome)
        return this.finish()
      }
      return resumeHost(this.keep(slot, outcome, grant), () => this.join())
    }
    if (this.grant(Fact.promise) & slotCode.wait) return task.then(took)
    return settlesNow(task).then(ready => ready ? task.then(took) : this.finish())
  }

  private keep(slot: number, outcome: Outcome, grant: number) {
    const { run } = this
    if (grant & slotCode.deadline && run.timers.get(slot)?.expired()) {
      run.leases.retireTimer(slot)
      outcome = { kind: "pipelineTimedOut" }
    }
    run.leases.started.delete(slot)
    this.at++
    this.ending = Boolean(grant & slotCode.ending)
    remember(run, slot, outcome)
    this.results.push({ slot, outcome } as ToolSettlement)
    const fault = outcome.kind === "fault" ? outcome : undefined
    return scoped(run, fatal(outcome) ? Fact.fatal : 0, () => run.errors[fault!.error])
  }
}

export function bindBatch(run: OpenRun) {
  bindTimer(run)
  run.drainTools = () => cleanup(run)
  run.disposeTools = () => dispose(run)
  run.closeProgram = slot => closeProgram(run, slot)
  run.settle = (effect, slots) => {
    const reply = new Batch(run, effect, slots).start()
    return reply instanceof Promise ? reply.catch(error => run.failed(effect.id, error)) : reply
  }
}

function bindTimer(run: OpenRun) {
  run.timedLaunch = (slot, timer, launch, track) => {
    const reply = timer.read(launch)
    function take(result: Awaited<typeof reply>): Outcome {
      if (result.kind === "settled") return result.value
      run.leases.retireTimer(slot)
      return { kind: "pipelineTimedOut" }
    }
    return reply instanceof Promise ? track(reply.then(take, run.fault)) : take(reply)
  }
}
