import { inspect } from "node:util"
import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { Script } from "./upgrade-fixture"

const errors = [
  { usagePolicy: { onMissing: "zero" } },
  { usagePolicy: { onMissing: "estimate" } },
  { usagePolicy: { estimateTimeoutMs: -1 } },
  { eventBufferLimits: { maxBytes: 0 } },
  { ledgerLimits: { maxModelCalls: 0 } },
  { interceptors: [3] },
  { trace: { traceId: 42, parentSpanId: {} } },
]
async function tryRun(options: object, lead: boolean) {
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  const definition = defineAgent({ id: "lead", provider: "p", model: "gpt-6-luna", instructions: "x" })
  let phase = "create"
  try {
    if (lead) {
      const team = createManagedAgentTeam({ registry, lead: definition, leadSessionOptions: options })
      phase = "run"
      try { return (await team.run("hi")).text } finally { await team.dispose() }
    }
    const session = definition.createSession({ ...options, registry })
    try {
      phase = "inject"
      session.inject("hi")
      phase = "runPending"
      return (await session.runPending())?.text
    } finally { await session.close() }
  } catch (error) {
    return [phase, (error as Error).name, (error as Error).message]
  }
}

it("reports the option at run time when input was queued before the first run", async () => {
  const rows = []
  for (const options of errors) rows.push([await tryRun(options, false), await tryRun(options, true)])
  expect(inspect(rows, { depth: null, breakLength: 110 })).toMatchInlineSnapshot(`
    "[
      [
        [ 'runPending', 'TypeError', 'usage policy onMissing is invalid' ],
        [ 'run', 'TypeError', 'usage policy onMissing is invalid' ]
      ],
      [
        [ 'runPending', 'TypeError', 'estimate usage policy requires an estimator with a non-empty id' ],
        [ 'run', 'TypeError', 'estimate usage policy requires an estimator with a non-empty id' ]
      ],
      [
        [ 'runPending', 'RangeError', 'estimateTimeoutMs must be a positive safe integer' ],
        [ 'run', 'RangeError', 'estimateTimeoutMs must be a positive safe integer' ]
      ],
      [
        [ 'runPending', 'RangeError', 'maxBytes must be a positive safe integer' ],
        [ 'run', 'RangeError', 'maxBytes must be a positive safe integer' ]
      ],
      [
        [ 'runPending', 'RangeError', 'maxModelCalls must be a positive safe integer' ],
        [ 'run', 'RangeError', 'maxModelCalls must be a positive safe integer' ]
      ],
      [ 'ok', 'ok' ],
      [ 'ok', 'ok' ]
    ]"
  `)
})
