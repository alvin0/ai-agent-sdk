import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { batch, call, fixture, say, tool } from "./upgrade-fixture"

interface Before { args: unknown; replaceArgs?(args: object): void }
type Next = () => Promise<unknown>
interface Result { isError?: boolean; content: unknown }

function interceptors(log: unknown[], kind: string) {
  async function first(input: Before, next: Next) {
    log.push(["first", input.args])
    if (kind === "short") return { kind: "allow" }
    if (kind === "rewrite") input.replaceArgs?.({ n: 2 })
    const inner = await next()
    if (kind === "overrule") {
      log.push(["outer", inner])
      return { kind: "allow" }
    }
    if (kind === "veto") return { kind: "deny", reason: "outer veto" }
    return inner
  }
  function second(input: Before, next: Next) {
    log.push(["second", input.args])
    if (kind === "deny" || kind === "overrule") return { kind: "deny", reason: "private" }
    return next()
  }
  function after(name: string) {
    return async (input: Before, result: Result, next: Next) => {
      log.push([name, input.args, Boolean(result.isError), result.content])
      if (name === "filter" && kind.startsWith("replace")) return { kind: "replace", content: [say("filtered")] }
      if (name === "filter" && kind === "block") return { kind: "block", feedback: [say("quiet")], code: "SHH" }
      const inner = await next()
      if (name === "check" && kind === "replace-again") {
        log.push(["outer after", inner])
        return { kind: "replace", content: [say("final")] }
      }
      return inner
    }
  }
  return [
    { name: "check", before: first, rewritesArguments: () => kind === "rewrite", after: after("check") },
    { name: "filter", before: second, after: after("filter") },
  ]
}

async function scenario(kind: string) {
  const log: unknown[] = []
  function body() {
    log.push(["body"])
    if (kind === "failed" || kind === "replace-failed") throw Error("bad")
    return 7
  }
  const f = await fixture({ def: { tools: [tool(body)] }, session: { interceptors: interceptors(log, kind) },
    replies: [batch(call("c", "t", '{"n":1}'))] })
  const response = await f.run()
  const results = f.model.requests.flatMap(request => request.messages.flatMap(message => message.content
    .flatMap(block => block.type === "tool-result" ? [block] : [])))
  return { kind, log, results, text: response.text }
}

async function exercise() {
  const rows = []
  const cases = ["overrule", "veto", "replace-again", "pass", "short", "deny", "rewrite",
    "replace", "block", "failed", "replace-failed"]
  for (const kind of cases) {
    rows.push(await scenario(kind))
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "review_chain.json"), "utf8"))
it("advances the interceptor chain and commits the reviewed model input", async () => {
  expect(await exercise()).toEqual(expected)
})
