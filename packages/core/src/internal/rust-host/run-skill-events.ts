import type { SkillCatalog } from "../../agent/skill/catalog.ts"
import type { RunCapabilities } from "./run-capabilities.ts"
import type { SessionData } from "./run-ports.ts"
import type { Payload, Wave } from "./run-lifecycle-wave.ts"
import { performLifecycleWave } from "./run-lifecycle-wave.ts"
import { LifecycleHookStop } from "./agent-hook-stop.ts"

type Port = (packet: string) => string
type Command = null | { stop: string } | { wave: Wave; payload: Payload }
type Session = NonNullable<RunCapabilities["lifecycle"]>
export type SkillBinding = { port: Port; catalog: SkillCatalog }

export function skillBinding(engine: SessionData, catalog: SkillCatalog | undefined): SkillBinding | undefined {
  if (!catalog || !engine.skillLifecycle) return
  return { port: engine.skillLifecycle.bind(engine), catalog }
}

function advance(port: Port, packet: object): Command {
  return JSON.parse(port(JSON.stringify(packet))) as Command
}

export function skillEvents(direct: RunCapabilities | undefined, signal: AbortSignal, position?: object) {
  const life = direct?.lifecycle
  if (!direct || !life?.skills) return
  const { port, catalog } = life.skills
  const active = catalog.activatedSummaries().map(({ id, source }) => ({ id, source }))
  const effect = advance(port, { start: { active } })
  if (!effect) return
  const identity = direct.lifecycleIdentity ?? { conversationId: direct.conversationId, runId: direct.runId }
  return perform(life, port, effect, signal, { ...identity, ...position })
}

async function perform(life: Session, port: Port, effect: Command, signal: AbortSignal, identity: object) {
  while (effect) {
    if ("stop" in effect) throw new LifecycleHookStop(effect.stop)
    const { wave, payload } = effect
    let handle = 0
    const reply = await performLifecycleWave(life.callbacks, {
      wave, payload: { ...identity, ...payload }, foreground: signal, background: life.signal,
      retain: () => handle++, completeBackground: life.completeBackground,
    })
    effect = advance(port, { reply })
    if (effect === null || !("stop" in effect)) signal.throwIfAborted()
  }
}
