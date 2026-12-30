import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import {
  createModelEvidenceReducer, diagnosticLineNumbers, reduceEvidence, type EvidenceReducer,
} from "@alvin0/ai-agent-sdk-core/tools"

const signal = new AbortController().signal
const text = "ready\n" + "compile work 🌏\n".repeat(40) + "FAIL! spec.ts:9\nmissing path\nexit 1"
const input = { text, signal, status: "fail" as const, requiredLines: [1] }

function proposal(lines: readonly number[], status: "pass" | "fail" = "fail") {
  const source = text.split("\n")
  return { status, lines: lines.map(line => ({ line, text: source[line - 1] ?? "" })) }
}

function selection() {
  return [...new Set([1, 2, ...diagnosticLineNumbers(text)])]
}

async function reductions() {
  const ids = selection()
  const fallback: EvidenceReducer = { async reduce() { throw Error("gone") } }
  const bad = { status: "fail" as const, lines: [{ line: 1, text: "changed" }] }
  const values = [proposal(ids), proposal(ids, "pass"), proposal([1, 2]), proposal([...ids, 1]), bad,
    proposal(ids.slice(1)), proposal(Array.from({ length: text.split("\n").length }, (_, i) => i + 1))]
  const outcomes = []
  for (const value of values) {
    outcomes.push(await reduceEvidence(input, { async reduce() { return value } }, [2]))
  }
  outcomes.push(await reduceEvidence(input, fallback), await reduceEvidence(input, fallback, [0]))
  return outcomes.map(({ accepted, reason, text: body }) =>
    ({ accepted, reason, text: body === text ? "original" : body }))
}

async function generate(maxInputBytes: number, maxOutputBytes: number) {
  const requests: unknown[] = []
  const model = createModelEvidenceReducer({ maxInputBytes, maxOutputBytes, async generate(request) {
    requests.push([request.system, request.prompt, request.signal === signal])
    return JSON.stringify(proposal(selection()))
  } })
  try {
    return { requests, result: await model.reduce(input) }
  } catch (error) {
    if (!(error instanceof Error)) throw error
    return { requests, error: error.message }
  }
}

async function rejections() {
  const reasons = []
  for (const value of ["{", "{}", '{"status":"fail","lines":0}', '{"status":"fail","lines":[{"line":0}]}',
    '{"status":"fail","lines":[null]}', '{"status":"pass","lines":[null]}', '{"status":"fail","lines":[{},null]}']) {
    const model = createModelEvidenceReducer({ async generate() { return value } })
    reasons.push((await reduceEvidence(input, model)).reason)
  }
  const decimals = JSON.stringify(proposal(selection())).replace('"line":1,', '"line":1.0,')
  const model = createModelEvidenceReducer({ async generate() { return decimals } })
  reasons.push((await reduceEvidence(input, model)).reason)
  for (const when of ["before", "during"]) {
    const caller = new AbortController()
    const called: boolean[] = []
    if (when === "before") caller.abort()
    const result = await reduceEvidence({ ...input, signal: caller.signal }, {
      async reduce(request) {
        called.push(request.signal === caller.signal)
        caller.abort()
        return proposal(selection())
      },
    })
    reasons.push([called, result.reason, result.text === text])
  }
  return reasons
}

async function exercise() {
  const diagnostics = [text, "ok\nclean\n", "one\npassed 4\na\nb\nc\nd\n", "a\nb\nFatalError\nc\n\nd"]
    .map(diagnosticLineNumbers)
  const models = []
  for (const [before, after] of [[10, 10], [780, 1000], [2000, 10], [2000, 1000]] as const) {
    models.push(await generate(before, after))
  }
  return { diagnostics, models, reductions: await reductions(), rejections: await rejections() }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "evidence.json"), "utf8"))

it("checks diagnostic lines, mandatory evidence, log identity and both model byte ceilings", async () => {
  expect(await exercise()).toEqual(expected)
})
