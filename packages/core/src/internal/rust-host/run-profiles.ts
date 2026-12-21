import { getProviderSelection } from "../rust-runtime/index.ts"
import type { ModelInvocationContext } from "../../observation/report.ts"

type Route = { adapter: boolean; transport: boolean }
interface Profiles {
  effect: { ownContext: boolean; bindLogger: boolean; batch: number; progress: false | number; measure: boolean; observe: boolean }[]
  model: { context: ("observation" | "scope")[]; routes: Route[] }[]
  teardown: number
  work: ("person" | "tool")[]
  accounting: ("required" | "unavailable" | null)[]
  output: string[]
  parent: "parentSpanId"
  session: "conversationId"
  finish: Record<"direct" | "registry", ("timing" | "report")[]>
  route: ("registry" | "adapter" | "transport")[]
  leases: Record<"detached" | "previous" | "opening", ("detached" | "around" | "invalidAround" | null)[]>
  owner: "agent-run"
  terminalOnly: boolean[]
  retainMessages: true
  ports: Partial<Record<string, Route>>
  failure: Record<"direct" | "registry", "receipt" | "throw">
  errors: Record<"binding" | "stopped" | "noStream" | "closed" | "policy" | "continuation" | "detached" |
    "around" | "invalidAround" | "missingAround", string>
}

function bind(packet: string) {
  const rows = JSON.parse(packet) as Profiles
  const outputs = new Set(rows.output)
  const effects = rows.effect.map(entry => ({ ...entry, rows, outputs }))
  return { effects, rows }
}
let profiles: ReturnType<typeof bind> | undefined
function installed() {
  return profiles ??= bind(getProviderSelection()!.runProfiles)
}

export function captureEffectEntry(direct: boolean, accounting: boolean, observer: boolean,
  logger: boolean, exact: boolean, events: boolean, work: boolean) {
  return installed().effects[Number(direct) | Number(accounting) << 1 | Number(observer) << 2 |
    Number(logger) << 3 | Number(exact) << 4 | Number(events) << 5 | Number(work) << 6]!
}

export function captureModelEntry(direct: boolean, adapter: boolean, transport: boolean,
  context: ModelInvocationContext | undefined) {
  const row = installed().rows.model[Number(direct) | Number(adapter) << 1 | Number(transport) << 2]!
  return row.routes[Number(row.context.some(key => Boolean(context?.[key])))]!
}

export function runProfile() { return installed().rows }
