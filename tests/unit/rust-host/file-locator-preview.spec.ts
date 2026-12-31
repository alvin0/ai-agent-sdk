import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { expect, it } from "vitest"
import type { SdkLogger, SkillReference } from "@alvin0/ai-agent-sdk-core/skills"
import { fileSystemSkillProviderPlugin } from "@alvin0/ai-agent-sdk-skill-filesystem"

it("recognizes the alternate directory-first locator saved by preview builds", async () => {
  const logger: SdkLogger = {
    child: () => logger, trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {},
  }
  const root = await mkdtemp(join(tmpdir(), "preview-skill-"))
  try {
    const directory = join(root, "review")
    const skillFile = join(directory, "SKILL.md")
    await mkdir(directory)
    await writeFile(skillFile, "---\nname: review\ndescription: Review.\n---\nInstructions\n")
    const provider = fileSystemSkillProviderPlugin({ roots: [root] })
    const query = { signal: new AbortController().signal, logger }
    const catalog = await provider.list(query)
    const candidate = catalog.candidates[0]
    if (candidate?.locator === undefined) throw new Error("missing locator")
    const revision = Reflect.get(Object(candidate.locator), "revision")
    const reference: SkillReference = { provider: provider.id, id: candidate.id, source: candidate.source,
      catalogRevision: catalog.revision, locator: { directory, skillFile, revision } }
    expect((await provider.load(reference, query))?.instructions).toContain("Instructions")
    await writeFile(skillFile, "---\nname: review\ndescription: Review.\n---\nReplacement instructions\n")
    expect(await provider.load(reference, query)).toBeUndefined()
  } finally { await rm(root, { recursive: true, force: true }) }
})
