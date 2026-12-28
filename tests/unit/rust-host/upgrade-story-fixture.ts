import { bare, batch, call, fixture, settle, sleep, tool } from "./upgrade-fixture"
import { question } from "./upgrade-direct-fixture"
import type { AgentSession } from "@alvin0/ai-agent-sdk-core/agent"

type Named = Record<string, unknown>
type Reactions = Record<string, (story: Story) => unknown>
type Replies = NonNullable<NonNullable<Parameters<typeof fixture>[0]>["replies"]>

/** One run as its application sees it. */
export interface Story {
  /** Callbacks, handlers and requests. */
  log: string[]
  events: string[]
  control: AbortController
  inject: (text: string) => void
}

interface Setup {
  replies: Replies
  def?: object
  /** Callbacks and handlers of the application. Each gets the story first. */
  session?: (story: Story) => object
  /** What the application does at the first event of a type. */
  on?: Reactions
  every?: (name: string, story: Story) => void
  show: RegExp
  how?: "run" | "stream"
}

const label = (e: Named) => {
  const named = e.call as Named | undefined
  const id = named?.callId ?? named?.id ?? e.callId
  const error = ((e.result as Named | undefined)?.error as Named | undefined)?.code
  return [e.type, e.kind, id, error].filter(part => part !== undefined).join(" ")
}

function plain(content: readonly unknown[]): string {
  return (content as Named[]).map(block => {
    if (block.type === "tool-call") return "call " + String(block.id)
    if (block.type === "tool-result") return (block.isError ? "failed " : "result ") + String(block.toolCallId ?? "")
    return String(block.text).slice(0, 40)
  }).join(", ")
}

export async function tell(o: Setup) {
  const log: string[] = [], events: string[] = [], control = new AbortController(), seen = new Set<string>()
  const story: Story = { log, events, control, inject: text => { f.session.inject(text) } }
  const f = await fixture({ control, slow: true, replies: o.replies.map(reply => () => {
    log.push("request with " + String(f.model.requests.at(-1)!.messages.length))
    return typeof reply === "function" ? reply() : reply
  }), def: { compaction: false, ...o.def }, session: o.session?.(story) ?? {} })
  const hear = (e: Named) => {
    const name = label(e)
    if (o.show.test(name)) events.push(name)
    o.every?.(name, story)
    for (const key of [String(e.type), name]) {
      if (seen.has(key) || !o.on?.[key]) continue
      seen.add(key)
      o.on[key](story)
    }
  }
  if (o.how === "stream") {
    const handle = f.session.stream("hi", { signal: control.signal })
    handle.result.catch(() => {})
    try { for await (const event of handle) hear(event as unknown as Named) } catch { /* The result tells it. */ }
    log.push(await handle.result.then(r => "done " + bare(r).outcome.reason.kind, (e: Error) => "threw " + e.message))
  } else {
    const end = await settle(f.run("hi", { onEvent: hear }))
    log.push(end instanceof Error ? "threw " + end.message : "done " + bare(end).outcome.reason.kind)
  }
  await sleep(4)
  const { history } = f.session as AgentSession
  return { log, events, history: history.messages().map(m => m.role + ": " + plain(m.content)) }
}

export const ask = (id = "q") => call(id, "request_user_input", JSON.stringify(question))
export const act = (name: string, ms = 2, done?: () => void) => tool(async () => {
  await sleep(ms)
  done?.()
  return 1
}, name, true)
export { batch, call, sleep }
