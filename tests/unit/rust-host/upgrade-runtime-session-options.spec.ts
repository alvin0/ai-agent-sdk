import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import { Script } from "./upgrade-fixture"

async function fixture() {
  const provider = defineModelProviderPlugin({ id: "p", family: "p", displayName: "P",
    routes: ["p"], setup(host) { host.registerAdapter(new Script([])) } })
  const runtime = await createAgentRuntime({ providers: [provider] })
  const input = { id: "lead", instructions: "Answer.", model: { provider: "p", id: "gpt-6-luna" } }
  return { runtime, input }
}

it("reads runtime limit overrides after the other limits and preserves the order of repeated reads", async () => {
  const { runtime, input } = await fixture()
  try {
    const agent = runtime.agent(input)
    const reads: string[] = []
    const runtimeLimits = {
      get maxSteps() { reads.push("steps"); return 3 },
      get maxToolCalls() { reads.push("calls"); return 1 },
      get maxTotalTokens() { reads.push("tokens"); return 1000 },
      get observerTimeoutMs() { reads.push("observer"); return 3000 },
    }
    const session = agent.createSession({ runtimeLimits })
    await session.close()
    expect(reads).toMatchInlineSnapshot(`
      [
        "steps",
        "calls",
        "tokens",
        "observer",
        "steps",
        "steps",
        "steps",
        "calls",
        "calls",
        "observer",
      ]
    `)
  } finally { await runtime.close() }
})

it("validates supported fields before inaccessible values and never runs an option accessor", async () => {
  const { runtime, input } = await fixture()
  const accesses: string[] = []
  try {
    const agent = runtime.agent(input)
    const options = { get strictSkillCandidates() { accesses.push("strict"); return false } }
    const cases = [
      () => agent.createSession({
        get hooks() { accesses.push("hooks"); return {} }, bad: undefined,
      } as unknown as typeof options),
      () => agent.createSession(options),
      () => runtime.agent({ ...input, get effort() { accesses.push("effort"); return "medium" } }),
      () => runtime.agent({ ...input, effort: null as unknown as string }),
    ]
    const errors = cases.map(run => {
      try { run(); return undefined } catch (error) {
        if (error instanceof TypeError) return error.message
        throw error
      }
    })
    expect({ errors, accesses }).toMatchInlineSnapshot(`
      {
        "accesses": [],
        "errors": [
          "Runtime session options contain unsupported fields",
          "Composition metadata must not use accessors",
          "Composition metadata must not use accessors",
          "Runtime agent effort must be a string",
        ],
      }
    `)
  } finally { await runtime.close() }
})
