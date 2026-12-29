import { resumeHost } from "./host-executor.ts"
import type { Effect, Completion } from "./run-protocol.ts"
import { applyEffects } from "./run-effect-driver.ts"
import { waveGrant } from "./run-wave-grants.ts"
import type { OpenRun, Context } from "./run-effect-ports.ts"

type Apply = (replies: Completion[] | null | undefined) => unknown
type Wave = { run: OpenRun; effects: Effect[]; context?: Context | undefined; apply: Apply }

function deliver({ run, effects, context, apply }: Wave, flags: number) {
  const first = effects[0]
  const plan = context?.step?.plan
  const facts = [plan === "commit", !!first, run.runSignal.aborted, plan === "cleanup", plan === "late",
    first?.kind === "afterToolBatch", context?.hookTiming !== undefined]
  const mask = facts.reduce((bits, fact, bit) => bits | Number(fact) << (bit + 4), flags)
  const grant = waveGrant(mask)
  const commit = () => resumeHost(run.perform(first!, context), reply => apply([reply]))
  if (grant & 4) return commit()
  const signal = grant & 8 ? new AbortController().signal : run.runSignal
  run.marks.threw = run.marks.reached = false
  if (grant & 16) return resumeHost(run.lingerExecution(first!), commit)
  if (grant & 64) return run.resumeHook(effects, apply, context, signal, !!(grant & 32))
  return applyEffects(signal, effects, run.perform, apply, context)
}

function announced(wave: Wave, flags: number) {
  const { effects, context, run, apply } = wave
  const bits = flags | (context?.notification === "hold" ? 4 : 0) | (effects[0]?.kind === "executeTool" ? 8 : 0)
  if (waveGrant(bits) & 2) {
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
    const flags = (listen !== undefined ? 1 : 0) | (heard !== undefined ? 2 : 0)
    const wave = { run, effects, context, apply }
    if (!(waveGrant(flags) & 1)) return deliver(wave, flags)
    return resumeHost(listen!(heard as number), () => announced(wave, flags))
  }
}
