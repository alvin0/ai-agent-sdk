import { readFileSync } from "node:fs"
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { dirname, join, relative } from "node:path"
import { expect, it } from "vitest"
import {
  DEFAULT_FILE_NAMES, DEFAULT_INTRO, DEFAULT_MAX_BYTES, DEFAULT_MAX_NESTED_DIRS,
  DEFAULT_MAX_TRACKED_SCOPES, DEFAULT_PROJECT_ROOT_MARKERS, DEFAULT_RETRACTION, DEFAULT_SECTION_ID,
  ancestorChain, byDepthThenPath, createProjectInstructionsSection, dedupeByContent,
  defaultFilePathFromTouch, descendantDirsBetween, findProjectRoot, renderInstructions,
} from "@alvin0/ai-agent-sdk-instructions-node"

const defaults = [DEFAULT_SECTION_ID, DEFAULT_FILE_NAMES, DEFAULT_PROJECT_ROOT_MARKERS, DEFAULT_INTRO,
  DEFAULT_RETRACTION, DEFAULT_MAX_BYTES, DEFAULT_MAX_NESTED_DIRS, DEFAULT_MAX_TRACKED_SCOPES]
const touches = [false, true].map(failed => ({
  failed, toolName: "lookup", rawArguments: JSON.stringify({ file_path: "  src/a/code.ts  " }),
}))

function render() {
  const config = {
    id: "rules", cwd: "root", globalFile: undefined, intro: "Read.", retractionText: DEFAULT_RETRACTION,
    fileNames: ["RULES"], projectRootMarkers: [".root"], perDirectory: "first" as const, nested: true,
    maxBytes: 156, maxFileBytes: 1024, maxNestedDirs: 1, maxTrackedScopes: 1, onNestedLimit: undefined,
    filePathFromTouch: defaultFilePathFromTouch,
  }
  const files = ["alpha", "other", "alpha", "z".repeat(300)].map((content, index) => ({
    content, absolutePath: "/work/" + index, displayPath: String(index), size: content.length, mtimeMs: 100 + index,
  }))
  const deduped = dedupeByContent(files)
  const output = renderInstructions(deduped, config)
  return { sources: deduped.map(file => file.displayPath), text: output?.text, revision: output?.revision,
    include: output?.included.map(file => file.displayPath), omit: output?.omitted.map(file => file.displayPath) }
}

async function discover(root: string) {
  await mkdir(join(root, ".root"))
  await mkdir(join(root, "src", "a"), { recursive: true })
  await writeFile(join(root, "global"), "Global.")
  await writeFile(join(root, "RULES"), "Local.")
  await writeFile(join(root, "src", "RULES"), "Source.")
  const paths = (path: string) => relative(root, path)
  const events: unknown[] = []
  const section = createProjectInstructionsSection({
    cwd: root, id: "rules", globalFile: join(root, "global"), fileNames: ["RULES"],
    projectRootMarkers: [".root"], perDirectory: "all", maxNestedDirs: 1, maxTrackedScopes: 1, intro: "Read.",
    onNestedLimit(limit) { events.push(limit) },
    filePathFromTouch(touch) { events.push(touch.toolName, touch.failed); return "src/a/code.ts" },
  })
  const scope = { agentId: "a", conversationId: "one" }
  const input = { step: 0, current: undefined, touches, scope, signal: new AbortController().signal }
  const state = await section.resolve(input)
  await section.resolve(input)
  const loaded = section.loadedPaths(scope).map(paths)
  await section.resolve({ ...input, scope: { ...scope, conversationId: "two" }, touches: [] })
  const folder = join(root, "src", "a")
  return {
    found: await findProjectRoot(folder, [".root"]) === root,
    ancestors: ancestorChain(root, folder).map(paths),
    descendants: descendantDirsBetween(root, "src/a/code.ts").map(paths),
    sorted: ["z", "a/b", "a"].sort(byDepthThenPath), touch: touches.map(t => defaultFilePathFromTouch(t) ?? null),
    events, text: state?.text, loaded, evicted: section.loadedPaths(scope).length,
  }
}

const parity = process.env.RUST_AGENT_FIXTURE ?? "rust/consumer/tests/parity.json"
it("shares project discovery helpers, nested notices and global file ordering", async () => {
  const root = await mkdtemp(join(tmpdir(), "instructions-public-"))
  try {
    const actual = { defaults, render: render(), discovery: await discover(root) }
    const expected: unknown = JSON.parse(readFileSync(join(dirname(parity), "instructions_public.json"), "utf8"))
    expect(actual).toEqual(expected)
  } finally { await rm(root, { recursive: true, force: true }) }
})
