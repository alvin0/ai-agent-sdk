import { toolFlow } from "../../../packages/core/src/internal/rust-host/tool-host-contract.ts"
import { beforeEach, expect, it, vi } from "vitest"
import { openEffects } from "./effect-fixture.ts"
import { sourceDiagnostics } from "./source-diagnostics.ts"
import * as port from "../../../packages/core/src/internal/rust-host/run-program-port.ts"

beforeEach(sourceDiagnostics)

it("reads checkpoint.call before freezing and returns its source diagnostic", async () => {
  const log: string[] = []
  const checkpoint = { get call() { log.push("call"); return undefined } }
  const direct = { programHost: {}, hooks: { checkpoint } }
  const attached = vi.spyOn(port, "runProgramPort").mockImplementation(() => ({} as never))
  const { effects, state } = openEffects(undefined, undefined, undefined, direct as never)
  try {
    const call = { toolName: "read", callId: "parent", rawArguments: "{}" }
    const tool = { call, args: {}, tool: { name: "read", execute: () => 1 } }
    const args = toolFlow<number>("leaseStore", state.leases, { tool, slot: 0, checkpoint: {} } as never)
    await effects.perform({ id: 1, kind: "startTool", turn: 1, step: 1, slot: 0, args,
      action: { op: "callUser", key: "launch", args: [{}] } } as never)
    const input = attached.mock.calls[0]![2]
    const child = new Proxy({ ...call }, { ownKeys(target) { log.push("freeze"); return Reflect.ownKeys(target) } })
    expect(await input.checkpoint(0, child as never)).toBe("callback.call is not a function")
    expect(log[0]).toBe("call")
    expect(log.filter(item => item === "call")).toHaveLength(1)
    expect(log).toContain("freeze")
  } finally {
    attached.mockRestore()
    await effects.close()
  }
})
