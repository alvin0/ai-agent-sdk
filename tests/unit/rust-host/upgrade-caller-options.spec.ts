import { expect, it } from "vitest"
import { defineAgent, ModelRegistry } from "@alvin0/ai-agent-sdk-core"
import { createManagedAgentTeam } from "@alvin0/ai-agent-sdk-core/agent"
import { accessInLayers, grantLayers, unreadablePaths, writableRoots } from "@alvin0/ai-agent-sdk-sandbox"
import { Script } from "./upgrade-fixture"

function inherited<T extends object>(fields: T): T { return Object.create(fields) as T }
class Entry {
  get path() { return "/workspace/locked" }
  get access() { return "deny" as const }
}
class Policy {
  get mode() { return "workspace-write" as const }
  get workspaceRoot() { return "/workspace" }
  get entries() { return [new Entry()] }
}
it("reads grants and policy entry getters even when they are not enumerable", () => {
  const options = inherited({ protectSubpaths: false })
  const rows = [new Policy(), inherited(new Policy())].map(policy => {
    const layers = grantLayers(policy, options)
    return [writableRoots(policy, options), unreadablePaths(policy, options),
      accessInLayers("/workspace/locked/a", layers.map(inherited))]
  })
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        {
          "denied": [
            "/workspace/locked",
          ],
          "roots": [
            "/workspace",
          ],
        },
        [
          "/workspace/locked",
        ],
        "deny",
      ],
      [
        {
          "denied": [
            "/workspace/locked",
          ],
          "roots": [
            "/workspace",
          ],
        },
        [
          "/workspace/locked",
        ],
        "deny",
      ],
    ]
  `)
})

it("reads inherited hook options at the same member boundaries as the caller", async () => {
  const events: string[] = []
  const registry = new ModelRegistry()
  registry.registerAdapter(["p"], new Script([]))
  const agent = (id: string) => defineAgent({ id, provider: "p", model: "gpt-6-luna", instructions: "x" })
  class SessionOptions {
    constructor(private readonly label: string) {}
    get hooks() {
      const label = this.label
      return { beforeStep() { events.push(label); return { kind: "proceed" as const } } }
    }
  }
  for (const shape of [new SessionOptions("class"), inherited(new SessionOptions("sub"))]) {
    const managed = createManagedAgentTeam({ lead: agent("lead"), registry, workerTemplate: agent("template"),
      progressUpdates: false, leadSessionOptions: shape, workerSessionOptions: new SessionOptions("worker") })
    await managed.spawn({ name: "work", task: "task" })
    await managed.whenQuiet()
    await managed.run("start")
    await managed.dispose()
  }
  expect(events).toMatchInlineSnapshot(`
    [
      "class",
      "sub",
    ]
  `)
})

import { createProjectInstructionsSection } from "@alvin0/ai-agent-sdk-instructions-node"
import { fileSystemSkills, fileSystemSkillProviderPlugin } from "@alvin0/ai-agent-sdk-skill-filesystem"

it("uses inherited identity and limits for filesystem discovery", async () => {
  class Settings {
    get id() { return "local-files" }
    get roots() { return [] }
    get maxCandidates() { return 1 }
    get maxBytes() { return 16 }
    get fileNames() { return ["help.md"] }
  }
  const rows = []
  for (const input of [new Settings(), inherited(new Settings())]) {
    const provider = fileSystemSkills(input)
    const plugin = fileSystemSkillProviderPlugin(input)
    const section = createProjectInstructionsSection(input)
    rows.push([provider.id, plugin.id, section.id, await provider.list({})])
  }
  expect(rows).toMatchInlineSnapshot(`
    [
      [
        "local-files",
        "local-files",
        "local-files",
        [],
      ],
      [
        "local-files",
        "local-files",
        "local-files",
        [],
      ],
    ]
  `)
})
