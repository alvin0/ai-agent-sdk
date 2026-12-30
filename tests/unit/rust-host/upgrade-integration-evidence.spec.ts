import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { createAgentRuntime } from "@alvin0/ai-agent-sdk-core"
import { defineModelProviderPlugin } from "@alvin0/ai-agent-sdk-core/provider"
import type { IntegrationOperationEvidenceFields } from "@alvin0/ai-agent-sdk-core/observability"
import { Script } from "./upgrade-fixture"

type Malformed = Record<string, string | number | Record<string, null>>

function cases(): Array<IntegrationOperationEvidenceFields | Malformed> {
  const base = { integrationSchemaVersion: 1, integrationFamily: "example", integrationOperation: "read",
    operationId: "request" } as const
  const attempt = { ...base, attemptId: "a", attemptNumber: 1 }
  const logical = { ...base, kind: "logical-start" as const }
  const start = { ...attempt, kind: "attempt-start" as const }
  const terminal = { ...attempt, kind: "attempt-terminal", status: "error",
    durationMs: 2.5, errorCode: "FAIL" } as const
  return [logical, start, terminal, { ...base, kind: "logical-terminal", status: "success", durationMs: 0 },
    { ...logical, integrationFamily: "é".repeat(32) }, { ...logical, integrationFamily: "é".repeat(33) },
    { ...logical, operationId: " " }, { ...logical, integrationOperation: "x".repeat(65) },
    { ...start, attemptNumber: 0 }, { ...start, attemptNumber: 2 ** 53 }, { ...start, attemptId: "" },
    { ...terminal, durationMs: -1 }, { ...terminal, errorCode: "" },
    { ...logical, integrationFamily: "\ue000".repeat(22) },
    { ...logical, kind: { "logical-start": null } }, { ...terminal, status: { error: null } }]
}

async function exercise() {
  const plugin = defineModelProviderPlugin({ id: "fixture", family: "fixture", displayName: "Fixture",
    routes: ["p"], setup(registry) { registry.registerAdapter(new Script([])) } })
  const runtime = await createAgentRuntime({ providers: [plugin] })
  try {
    const logger = runtime.logger()
    return cases().map(record => {
      try {
        logger.info("operation", record)
        return record
      } catch (error) {
        return (error as Error).message
      }
    })
  } finally {
    await runtime.close()
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "integration.json"), "utf8"))

it("admits operation and attempt fields in the public logger with the recorded bounds", async () => {
  expect(await exercise()).toEqual(expected)
})
