import { readFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { expect, it } from "vitest"
import { gate } from "./team-script-fixture"
import { answer, fixture } from "./upgrade-fixture"

async function sample() {
  const log: string[] = []
  const release = gate()
  const replies = [answer("first"), () => {
    log.push("summary request")
    release.open()
    return answer("summary")
  }, answer("last")]
  const { run } = await fixture({ replies,
    def: { model: "gpt-6-luna", compaction: { auto: true, retainTokens: 20, maxInputTokens: 1000 } } })
  await run("one two three four five six seven eight nine ten ".repeat(180))
  let done: Promise<void> | undefined
  const result = await run("second", { onEvent({ type }: { type: string }) {
    if (type !== "compaction-start") return
    log.push("start")
    done = release.passed().then(() => { log.push("ready") })
    return done
  } })
  await done
  return { log, text: result.text }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("orders a slow compaction-start listener and the automatic summary request", async () => {
  const expected = readFileSync(join(dirname(parity), "compaction_listener.json"), "utf8")
  expect(await sample()).toEqual(JSON.parse(expected))
})
