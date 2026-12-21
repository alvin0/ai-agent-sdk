import { agentPolicy } from "./agent-policy.ts"
import type { ManagedAgentTeam } from "../../agent/team/managed.ts"
import type { ManagedMemoryEntry } from "../../agent/team/managed-types.ts"
import { storePort, type MemoryCall } from "./run-team-store.ts"
export type { MemoryCall } from "./run-team-store.ts"

export type MemoryHost = ReturnType<typeof memoryHost>

export function memoryHost(...args: Parameters<typeof storePort>) {
  const { config, persistence, open, invoke, execute, unwrap } = storePort(...args)
  const binding = agentPolicy<{
    open: boolean; snapshot: { action: "snapshot" }; member: number; tool: MemoryCall["tool"]
  }>("teamPortStore", persistence !== undefined)
  async function control(member: number, tool: MemoryCall["tool"], args: unknown, signal: AbortSignal) {
    if (binding.open) await open(signal)
    return invoke(member, tool, args, signal)
  }
  async function consolidate(summarize: Parameters<ManagedAgentTeam["consolidateMemory"]>[0], signal: AbortSignal) {
    if (binding.open) await open(signal)
    const rows = unwrap(await execute(binding.snapshot, signal))
    const note = await summarize(rows as unknown as readonly ManagedMemoryEntry[])
    await invoke(binding.member, binding.tool, note, signal)
  }
  return { config, persistence, control, consolidate }
}
