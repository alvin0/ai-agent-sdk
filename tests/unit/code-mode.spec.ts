import { describe, expect, it } from 'vitest'
import { createAgentRuntime, ModelAdapter, ToolCallId } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, StreamChunk, RuntimeAgentRunEvent, RuntimeAgentSessionOptions } from '@alvin0/ai-agent-sdk-core'
import { defineTool } from '@alvin0/ai-agent-sdk-core/agent'
import type { ToolDefinition } from '@alvin0/ai-agent-sdk-core/agent'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import {
  createCodeModeTool, DEFAULT_CODE_MODE_LIMITS, renderCodeModeTypes, resolveCodeModeLimits,
  type CodeModeExecutor, type CodeModeRequest,
} from '../../packages/code-mode/src/index.ts'
import { createQuickJsCodeExecutor } from '../../packages/code-mode-quickjs/src/index.ts'

const double = defineTool({
  name: 'double', description: 'Double a number.',
  parameters: { type: 'object', properties: { n: { type: 'number' } }, required: ['n'] },
  async execute(args: { n: number }) { return { value: args.n * 2 } },
})

const slow = defineTool({
  name: 'slow', description: 'Answer after a delay.',
  parameters: { type: 'object', properties: { ms: { type: 'number' } }, required: ['ms'] },
  async execute(args: { ms: number }, context) {
    await new Promise<void>((resolve) => {
      const timer = setTimeout(resolve, args.ms)
      context.signal.addEventListener('abort', () => { clearTimeout(timer); resolve() }, { once: true })
    })
    return { done: true }
  },
})

interface RunOptions {
  readonly tools?: readonly ToolDefinition[]
  readonly session?: RuntimeAgentSessionOptions
  readonly grant?: readonly string[] | false
}

/** One scripted model round that calls `run_code` with `code`, then stops. */
async function runCode(tool: ToolDefinition, code: string, options: RunOptions = {}): Promise<unknown[]> {
  let round = 0
  const outputs: unknown[] = []
  class Scripted extends ModelAdapter {
    override async resolveModel(provider: string, id: string) { return { provider, id, name: id } }
    override async *stream(_request: GenerateOptions): AsyncIterable<StreamChunk> {
      if (++round === 1) {
        yield { type: 'block-end', index: 0, block: { type: 'tool-call', id: ToolCallId('code-1'), name: tool.name, arguments: JSON.stringify({ code }) } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
      } else {
        yield { type: 'block-end', index: 0, block: { type: 'text', text: 'done' } }
        yield { type: 'finish', reason: { kind: 'stop' } }
      }
    }
  }
  const runtime = await createAgentRuntime({ providers: [defineModelProviderPlugin({
    id: 'fixture', routes: ['fixture'], displayName: 'code mode fixture',
    setup(registrar) { registrar.registerAdapter(new Scripted()) },
  })] })
  try {
    const children = options.tools ?? [double]
    const grant = options.grant ?? children.map(child => child.name)
    const session = runtime.agent({
      id: 'code', model: { provider: 'fixture', id: 'scripted' }, instructions: 'Use code.',
      tools: [tool, ...children], maxTurns: 4, compaction: false,
    }).createSession({
      ...grant === false ? {} : { experimentalPrograms: [{ tool: tool.name, allow: [...grant], maxCalls: 10 }] },
      ...options.session,
    })
    await session.run('Start.', { onEvent(event: RuntimeAgentRunEvent) {
      if (event.type === 'tool-result') outputs.push(event.output)
    } })
    return outputs
  } finally { await runtime.close() }
}

/** Test-only executor: interprets a tiny fixed script instead of running code. */
function fakeExecutor(behaviour: (request: CodeModeRequest, bridge: Parameters<CodeModeExecutor['execute']>[1]) => ReturnType<CodeModeExecutor['execute']>): CodeModeExecutor & { readonly requests: CodeModeRequest[] } {
  const requests: CodeModeRequest[] = []
  return { id: 'fake', requests, async execute(request, bridge) { requests.push(request); return behaviour(request, bridge) } }
}

const text = (value: unknown): string => JSON.stringify(value)

describe('code-mode tool', () => {
  it('runs code through the executor and reaches granted tools only through the bridge', async () => {
    const executor = fakeExecutor(async (_request, bridge) => {
      const child = await bridge.call('double', { n: 21 })
      return { logs: [], result: child.ok ? child.value : child.code }
    })
    const outputs = await runCode(createCodeModeTool({ executor, prelude: 'const helper = 1' }), 'return 42')
    expect(outputs).toContainEqual(expect.objectContaining({ isError: false, value: { result: { value: 42 } } }))
    const [request] = executor.requests
    expect(request?.code).toBe('return 42')
    expect(request?.prelude).toBe('const helper = 1')
    expect(request?.catalog.map(entry => entry.name)).toEqual(['double'])
    expect(request?.limits).toEqual(DEFAULT_CODE_MODE_LIMITS)
  })

  it('refuses to run without a program grant', async () => {
    const executor = fakeExecutor(async () => ({ logs: [], result: 1 }))
    const outputs = await runCode(createCodeModeTool({ executor }), 'return 1', { grant: false })
    expect(text(outputs)).toContain('PROGRAM_NOT_GRANTED')
    expect(executor.requests).toHaveLength(0)
  })

  it('passes executor errors to the model with their code', async () => {
    const executor = fakeExecutor(async () => ({ logs: [], error: { code: 'PROGRAM_FAILED', message: 'boom' } }))
    const outputs = await runCode(createCodeModeTool({ executor }), 'throw 1')
    expect(outputs).toContainEqual(expect.objectContaining({ isError: true }))
    expect(text(outputs)).toContain('PROGRAM_FAILED')
  })

  it('fails closed when the executor itself throws', async () => {
    const executor = fakeExecutor(async () => { throw new Error('secret internal detail') })
    const outputs = await runCode(createCodeModeTool({ executor }), 'return 1')
    expect(text(outputs)).toContain('EXECUTOR_FAILED')
    expect(text(outputs)).not.toContain('secret internal detail')
  })

  it('refuses results larger than maxResultBytes', async () => {
    const executor = fakeExecutor(async () => ({ logs: [], result: 'x'.repeat(64) }))
    const outputs = await runCode(createCodeModeTool({ executor, limits: { maxResultBytes: 16 } }), 'return 1')
    expect(text(outputs)).toContain('PROGRAM_RESULT_TOO_LARGE')
  })

  it('returns captured logs next to the result', async () => {
    const executor = fakeExecutor(async () => ({ logs: ['a', 'b'], result: true }))
    const outputs = await runCode(createCodeModeTool({ executor }), 'return true')
    expect(outputs).toContainEqual(expect.objectContaining({ value: { result: true, logs: ['a', 'b'] } }))
  })

  it('validates options eagerly', () => {
    expect(() => resolveCodeModeLimits({ wallMs: 0 })).toThrow(RangeError)
    expect(() => resolveCodeModeLimits({ cpuMs: 1.5 })).toThrow(RangeError)
    expect(() => createCodeModeTool({ executor: {} as CodeModeExecutor })).toThrow(TypeError)
    expect(createCodeModeTool({ executor: fakeExecutor(async () => ({ logs: [] })), name: 'js' }).name).toBe('js')
  })
})

describe('code-mode-quickjs executor', () => {
  it.each([
    ['async', 'const a = await tools.double({ n: 2 }); const [b, c] = await Promise.all([callTool("double", { n: a.value }), callTool("double", { n: 1 })]); return [a.value, b.value, c.value]'],
    ['sync', 'const a = tools.double({ n: 2 }); return [a.value, callTool("double", { n: a.value }).value, callTool("double", { n: 1 }).value]'],
  ] as const)('runs %s code in a real QuickJS worker', async (mode, code) => {
    const outputs = await runCode(createCodeModeTool({ executor: createQuickJsCodeExecutor({ mode }) }), code)
    expect(outputs).toContainEqual(expect.objectContaining({ isError: false, value: { result: [4, 8, 2] } }))
  }, 20_000)

  it.each(['sync', 'async'] as const)('supports quoted names in %s mode', async mode => {
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor({ mode }) })
    const code = (mode === 'sync' ? 'return ' : 'return await ') + "tools['a-b']({n: 3})"
    const outputs = await runCode(tool, code, { tools: [{ ...double, name: 'a-b' }] })
    expect(outputs).toContainEqual(expect.objectContaining({ value: { result: { value: 6 } } }))
  }, 20_000)

  it('exposes the granted catalog as TOOLS', async () => {
    const outputs = await runCode(createCodeModeTool({ executor: createQuickJsCodeExecutor() }), 'return TOOLS.map(tool => tool.name)')
    expect(outputs).toContainEqual(expect.objectContaining({ value: { result: ['double'] } }))
  }, 20_000)

  it('fails closed when QuickJS is not installed', async () => {
    const executor = createQuickJsCodeExecutor({ quickjsEntry: '/nonexistent/quickjs-emscripten/index.mjs' })
    const outputs = await runCode(createCodeModeTool({ executor }), 'return 1')
    expect(text(outputs)).toContain('EXECUTOR_UNAVAILABLE')
  })

  it('stops a CPU loop with the guest CPU limit', async () => {
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor(), limits: { cpuMs: 100 } })
    const outputs = await runCode(tool, 'for (;;) {}')
    expect(outputs).toContainEqual(expect.objectContaining({ isError: true }))
  }, 20_000)

  it('enforces the wall-clock limit across child calls', async () => {
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor(), limits: { wallMs: 300 } })
    const outputs = await runCode(tool, 'await callTool("slow", { ms: 2000 }); return 1', { tools: [slow] })
    expect(text(outputs)).toContain('PROGRAM_DEADLINE')
  }, 20_000)

  it('refuses tools outside the grant', async () => {
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor() })
    const outputs = await runCode(tool, 'try { await callTool("slow", { ms: 1 }) } catch (error) { return String(error.message) } return "called"',
      { tools: [double, slow], grant: ['double'] })
    expect(text(outputs)).toContain('PROGRAM_TOOL_NOT_ALLOWED')
  }, 20_000)

  it.each([
    ['async', 'const thenable = tools.then; const promised = await Promise.resolve(tools); return [typeof thenable, promised === tools, typeof tools[Symbol.iterator]]'],
    ['sync', 'return [typeof tools.then, typeof tools[Symbol.iterator], typeof tools.double]'],
  ] as const)('keeps the %s tools namespace from posing as a promise', async (mode, code) => {
    const outputs = await runCode(createCodeModeTool({ executor: createQuickJsCodeExecutor({ mode }) }), code)
    const expected = mode === 'async' ? ['undefined', true, 'undefined'] : ['undefined', 'undefined', 'function']
    expect(outputs).toContainEqual(expect.objectContaining({ isError: false, value: { result: expected } }))
  }, 20_000)

  it('validates options eagerly', () => {
    expect(() => createQuickJsCodeExecutor({ workerHeapMb: 0 })).toThrow(RangeError)
    expect(() => createQuickJsCodeExecutor({ mode: 'eval' as 'async' })).toThrow(TypeError)
    expect(createQuickJsCodeExecutor({ mode: 'sync' }).id).toBe('quickjs-sync')
  })
})

describe('code mode declarations', () => {
  const descriptor = {
    name: 'search-issue', description: 'Find */ issues.', output: 'declared' as const,
    parameters: {
      type: 'object', required: ['filter'], additionalProperties: false,
      $defs: { 'a/b': { type: 'array', items: { enum: ['open', 'closed'] } } },
      definitions: { limit: { type: ['integer', 'null'] } },
      properties: { filter: { $ref: '#/$defs/a~1b' }, limit: { $ref: '#/definitions/limit' } },
    },
    outputSchema: { type: 'object', additionalProperties: { type: 'number' } },
  }

  it('renders escaped comments, quoted names, optional fields and local references', () => {
    expect(renderCodeModeTypes([descriptor])).toBe([
      'declare const tools: {', '  /** Find * / issues. */',
      '  \'search-issue\'(input: { filter: Array<"open" | "closed">; limit?: number | null }): Promise<Record<string, number>>;',
      '};',
    ].join('\n'))
    expect(renderCodeModeTypes([{ ...descriptor, output: 'unsupported' }])).toContain('Promise<unknown>')
    const recursive = { definitions: { node: { $ref: '#/definitions/node' } }, $ref: '#/definitions/node' }
    expect(renderCodeModeTypes([{ ...descriptor, parameters: recursive }])).toContain('(input: unknown)')
  })

  it('adds an index signature only for an explicit extra-property schema', () => {
    const open = { type: 'object', properties: { a: { type: 'string' } } }
    const typed = { ...open, additionalProperties: { type: 'number' } }
    const render = (parameters: Record<string, unknown>) => renderCodeModeTypes([{ ...descriptor, parameters }])
    expect(render(open)).toContain('(input: { a?: string })')
    expect(render({ ...open, additionalProperties: true })).toContain('(input: { a?: string })')
    expect(render(typed)).toContain('(input: { a?: string; [key: string]: number | string | undefined })')
  })

  it('budgets UTF-8 bytes, skips oversized entries and lists omissions', () => {
    const tools = [{ ...descriptor, name: 'large', description: '界'.repeat(200) }, descriptor]
    const result = renderCodeModeTypes(tools, { maxBytes: 230 })
    expect(Buffer.byteLength(result)).toBeLessThanOrEqual(230)
    expect(result).toContain("'search-issue'(input:")
    expect(result).toContain('/* Omitted: large */')
    expect(renderCodeModeTypes(tools, { maxBytes: 1 })).toBe('')
  })

  it('publishes types by default and supports disabling the context', () => {
    const executor = fakeExecutor(async () => ({ logs: [] }))
    const tool = createCodeModeTool({ executor })
    expect(tool.experimentalProgramContext?.([descriptor])).toContain(renderCodeModeTypes([descriptor]))
    expect(tool.description).not.toContain('declare const')
    expect(createCodeModeTool({ executor, types: false }).experimentalProgramContext).toBeUndefined()
  })
})
