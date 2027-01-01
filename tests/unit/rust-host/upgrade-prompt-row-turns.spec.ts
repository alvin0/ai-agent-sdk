import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { History } from "@alvin0/ai-agent-sdk-core/agent"
import { answer, fixture } from "./upgrade-fixture"

async function turns(rewrite: boolean, caller: boolean, inject: boolean) {
  const trace: unknown[] = []
  const event = (value: unknown) => {
    const { type, turn } = value as { type: string; turn: number }
    if (type === "turn-start" || type === "step-start") trace.push([type, turn])
  }
  const session = {
    ...caller ? { history: new History() } : {},
    lifecycleHooks: { UserPromptSubmit: [{ handler({ prompt }: { prompt: string }) {
      return rewrite ? { updatedPrompt: "new " + prompt } : {}
    } }] },
  }
  const f = await fixture({ replies: [answer("1"), answer("2")], session, event })
  if (inject) {
    f.session.inject("a")
    await f.session.runPending({ onEvent: event })
  } else {
    await f.run("a")
  }
  await f.run("b")
  return trace
}

async function sample() {
  return {
    queued: await turns(true, false, true),
    external: await turns(true, true, true),
    normal: await turns(true, false, false),
    unchanged: await turns(false, false, true),
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("counts stored prompt rewrites and skips a new row for unchanged or fresh prompts", async () => {
  const expected = readFileSync(join(dirname(parity), "prompt_row_turns.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
