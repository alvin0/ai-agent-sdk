import type { EngineSession, SessionHistoryPort, SessionMemoryPort } from "./run-ports.ts"
import { flow, transport } from "./run-engine-session.ts"

export interface EngineBinding {
  engine: new (config: string) => EngineSession
  memory?: SessionMemoryPort | { callerMemory: object } | undefined
  history?: SessionHistoryPort | undefined
}

export function bindEngine({ engine: Engine, memory, history }: EngineBinding, configuration: object) {
  const caller = memory && "callerMemory" in memory ? memory.callerMemory : undefined
  if (caller) Object.assign(configuration, { callerMemory: 1 })
  const packet = JSON.stringify(configuration)
  let engine
  try { engine = new Engine(packet) }
  catch (error) { throw new TypeError((error as Error).message) }
  if (memory && !("callerMemory" in memory)) engine.attachMemory!(memory)
  if (history || caller) flow("callerStores", engine, history, caller)
  if (history) engine.attachHistory!(history)
  return transport(engine)
}
