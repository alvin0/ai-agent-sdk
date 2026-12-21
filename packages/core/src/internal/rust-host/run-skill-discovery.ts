import type { AgentSession } from "../../agent/define/session.ts"
import type { AgentSessionActivatedSkillSnapshot } from "../../agent/session-contract.ts"
import { prepareSkills } from "./agent-session-skills.ts"

/** Run a provider lookup under the session's skill operation deadline. */
export async function discoverRunSkills(
  owner: AgentSession, signal: AbortSignal, pending?: readonly AgentSessionActivatedSkillSnapshot[],
): Promise<void> {
  const catalog = owner.skills
  const cwd = owner.options.skillCwd
  const location = cwd === undefined ? {} : { cwd }
  if (pending?.length) {
    return prepareSkills(owner.definition, catalog, pending, {
      signal, skillLookup: scoped => scoped === undefined ? location : { ...location, signal: scoped },
      clearPending() {},
    })
  }
  if (catalog === undefined) return
  const limit = owner.definition.skillOptions.operationTimeoutMs
  const scoped = limit === undefined ? signal : AbortSignal.any([signal, AbortSignal.timeout(limit)])
  try {
    scoped.throwIfAborted()
    await catalog.discover({ ...location, signal: scoped })
  } catch (cause) {
    catalog.clearActivations()
    throw cause
  }
}
