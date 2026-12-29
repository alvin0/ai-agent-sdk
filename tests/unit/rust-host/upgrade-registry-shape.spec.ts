import { expect, it } from "vitest"
import { captureRuntimeSessionOptions } from "../../../packages/core/src/composition/agent/options.ts"
import { ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { defineAgent } from "@alvin0/ai-agent-sdk-core/agent"

it("reads and calls names once and rejects a non-array result before resolving tools", () => {
  const agent = defineAgent({
    id: "lists", provider: "offline", model: "gpt-6-luna", mode: "basic", instructions: "Answer.", compaction: false,
  })
  const calls: string[] = []
  const tools = {
    get names() {
      calls.push("read")
      return () => { calls.push("invoke"); return new Set(["read"]) }
    },
    get() { calls.push("get") },
  }
  expect(() => agent.createSession({ registry: new ModelRegistry(), tools } as never)).toThrow(TypeError)
  expect(calls).toEqual(["read", "invoke"])
})

const projection = [
  "conversationId", "tools", "toolSources", "skills", "memory", "skillCwd", "userInput", "approvals",
  "spillStore", "experimentalCodeMode", "experimentalPrograms", "interceptors", "contextSections", "hooks",
  "lifecycleHooks", "usagePolicy", "historyLimits", "imageRetention", "toolErrorRendering", "strictSkillCandidates",
  "onSkillDiagnostic", "ledgerLimits", "eventBufferLimits", "runtimeLimits", "compaction",
]

it("captures the complete runtime option projection once before running a capability", () => {
  const reads: PropertyKey[] = []
  const input = new Proxy(Object.fromEntries(projection.map(key => [key, undefined])), {
    getOwnPropertyDescriptor(target, key) {
      reads.push(key)
      return Reflect.getOwnPropertyDescriptor(target, key)
    },
  })
  const captured = captureRuntimeSessionOptions(input)
  expect(reads).toEqual(projection)
  expect(captured).toEqual({})
  expect(Object.isFrozen(captured)).toBe(true)
})

it("rejects an accessor before invoking it or capturing a tool", () => {
  const reads: string[] = []
  const input = {
    get tools() { reads.push("tools"); return [] },
    get onSkillDiagnostic() { reads.push("diagnostic"); return undefined },
  }
  expect(() => captureRuntimeSessionOptions(input)).toThrow("Composition metadata must not use accessors")
  expect(reads).toEqual([])
})
