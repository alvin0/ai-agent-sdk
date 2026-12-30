import { readFileSync } from 'node:fs'
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import {
  defineContextSection, ModelAdapter, ModelRegistry, ToolCallId,
  type GenerateOptions, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'
import { defineAgent, defineTool } from '@alvin0/ai-agent-sdk-core/agent'
import { createProjectInstructionsSection } from '@alvin0/ai-agent-sdk-instructions-node'

const file = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(file, 'project_context.json')
const args = '{"file_path":"src/api/handler.ts"}'

class Model extends ModelAdapter {
  readonly requests: string[][] = []
  async * stream(input: GenerateOptions): AsyncGenerator<StreamChunk> {
    this.requests.push(input.messages.flatMap(message =>
      message.source.kind === 'app' && message.source.producer?.startsWith('context-section:')
        ? message.content.flatMap(block => block.type === 'text' ? [block.text] : []) : []))
    if (this.requests.length === 1) {
      const block = { type: 'tool-call', id: ToolCallId('read-1'), name: 'read', arguments: args } as const
      yield { type: 'block-end', index: 0, block }
      yield { type: 'finish', reason: { kind: 'tool-calls' } }
      return
    }
    yield { type: 'text-delta', index: 0, text: 'done' }
    yield { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } }
    yield { type: 'finish', reason: { kind: 'stop' } }
  }
}

function workspace(root: string) {
  return Promise.all([
    mkdir(join(root, '.git')),
    writeFile(join(root, 'AGENTS.md'), 'Root rule.\n'),
    writeFile(join(root, 'AGENTS.override.md'), 'Top rule.\n'),
    writeFile(join(root, 'src/AGENTS.md'), 'Source rule.\n'),
    writeFile(join(root, 'src/api/AGENTS.md'), 'API rule.\n'),
  ])
}

async function recording(root: string) {
  const model = new Model()
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], model)
  const trace: unknown[] = []
  const tool = defineTool({
    name: 'read', description: 'Read a file', parameters: { type: 'object' },
    parse: input => input, execute: () => 'read',
  })
  const agent = defineAgent({
    id: 'project', provider: 'offline', model: 'test', instructions: 'test', tools: [tool],
    mode: 'basic', compaction: false,
  })
  const session = agent.createSession({
    registry,
    contextSections: [
      defineContextSection({
        id: 'facts', resolve({ current, step, scope, touches }) {
          const revision = String(trace.length + 1)
          trace.push({ step, current: current ?? null, agent: scope.agentId,
            conversation: !!scope.conversationId, touches })
          return { revision, text: 'Revision ' + revision }
        },
      }),
      createProjectInstructionsSection({ cwd: root, intro: 'Rules.' }),
    ],
  })
  try {
    await session.run('Read')
    await session.run('Continue')
    return { trace, requests: model.requests }
  } finally {
    await session.close()
  }
}

it('compares section scope, revisions, verbatim tool touches and nested workspace files', async () => {
  const root = await mkdtemp(join(tmpdir(), 'project-rules-'))
  try {
    await mkdir(join(root, 'src/api'), { recursive: true })
    await workspace(root)
    const report = await recording(root)
    expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
  } finally {
    await rm(root, { recursive: true, force: true })
  }
})
