import { WaveGrant as waveCode, WaveFacts as Fact } from "./run-guard-limits.ts"
import { resumeHost } from "./host-executor.ts"
import type { Effect, Completion } from "./run-protocol.ts"
import { applyEffects } from "./run-effect-driver.ts"
import { waveGrant } from "./run-wave-grants.ts"
import type { OpenRun, Context } from "./run-effect-ports.ts"

type Apply = (replies: Completion[] | null | undefined) => unknown
type Wave = { run: OpenRun; effects: Effect[]; context?: Context | undefined; apply: Apply }

function deliveryFacts(run: OpenRun, context: Context | undefined, first: Effect | undefined) {
  const plan = context?.step?.plan
  return Number(plan === "commit") * Fact.commit | Number(Boolean(first)) * Fact.first
    | Number(run.runSignal.aborted) * Fact.aborted | Number(plan === "cleanup") * Fact.cleaning
    | Number(plan === "late") * Fact.late | Number(first?.kind === "afterToolBatch") * Fact.afterBatch
    | Number(context?.hookTiming !== undefined) * Fact.timed
}

function deliver({ run, effects, context, apply }: Wave, flags: number) {
  const first = effects[0]
  const grant = waveGrant(flags | deliveryFacts(run, context, first))
  const commit = () => resumeHost(run.perform(first!, context), reply => apply([reply]))
  if (grant & waveCode.commit) return commit()
  const signal = grant & waveCode.cleanup ? new AbortController().signal : run.runSignal
  run.marks.threw = run.marks.reached = false
  if (grant & waveCode.linger) return resumeHost(run.lingerExecution(first!), commit)
  if (grant & waveCode.timed) return run.resumeHook(effects, apply, context, signal, !!(grant & waveCode.late))
  return applyEffects(signal, effects, run.perform, apply, context)
}

function announced(wave: Wave, flags: number) {
  const { effects, context, run, apply } = wave
  const bits = flags | (context?.notification === "hold" ? Fact.hold : 0)
    | (effects[0]?.kind === "executeTool" ? Fact.execute : 0)
  if (waveGrant(bits) & waveCode.hold) {
    const listen = run.direct!.listen!
    const heard = listen()
    wave.apply = replies => resumeHost(heard, () => apply(run.runSignal.aborted ? null : replies))
  }
  return deliver(wave, bits)
}

export function bindWave(run: OpenRun) {
  run.resume = (effects, apply, context) => {
    const listen = run.direct?.listen
    const heard = context?.heard
    const flags = (listen !== undefined ? Fact.listener : 0) | (heard !== undefined ? Fact.heard : 0)
    const wave = { run, effects, context, apply }
    if (!(waveGrant(flags) & waveCode.listen)) return deliver(wave, flags)
    return resumeHost(listen!(heard as number), () => announced(wave, flags))
  }
}
