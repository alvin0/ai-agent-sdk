import { describe, expect, it } from 'vitest'
import { createAgentRuntime, ModelAdapter, ToolCallId } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, StreamChunk, RuntimeAgentRunEvent, RuntimeAgentSessionOptions } from '@alvin0/ai-agent-sdk-core'
import { createMemorySpillStore, defineTool } from '@alvin0/ai-agent-sdk-core/agent'
import type { ToolDefinition } from '@alvin0/ai-agent-sdk-core/agent'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import {
  createCodeModeTool, DEFAULT_CODE_MODE_LIMITS, renderCodeModeTypes, resolveCodeModeLimits,
  type CodeModeExecutor, type CodeModeRequest,
} from '../../packages/code-mode/src/index.ts'
import { countedBridge } from '../../packages/code-mode/src/output.ts'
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
  readonly mode?: 'basic' | 'deep-human-in-loop'
  readonly tools?: readonly ToolDefinition[]
  readonly session?: RuntimeAgentSessionOptions
  readonly checkRounds?: (rounds: number) => void
  readonly directCall?: { name: string; args: unknown }
  readonly signal?: AbortSignal
  readonly grant?: readonly string[] | false
}

/** One scripted tool-call round, followed by a final answer. */
async function runCode(tool: ToolDefinition, code: string, options: RunOptions = {}): Promise<unknown[]> {
  let round = 0
  const outputs: unknown[] = []
  class Scripted extends ModelAdapter {
    override async resolveModel(provider: string, id: string) { return { provider, id, name: id } }
    override async *stream(_request: GenerateOptions): AsyncIterable<StreamChunk> {
      if (++round === 1) {
        yield { type: 'block-end', index: 0, block: { type: 'tool-call', id: ToolCallId('code-1'),
          name: options.directCall?.name ?? tool.name, arguments: JSON.stringify(options.directCall?.args ?? { code }),
        } }
        yield { type: 'finish', reason: { kind: 'tool-calls' } }
      } else if (round === 2 && options.session?.runtimeLimits?.maxTurnDurationMs) {
        yield { type: 'block-end', index: 0, block: { type: 'tool-call', id: ToolCallId('submit'), name: 'submit_result',
          arguments: JSON.stringify({ summary: 'Answered', evidence: ['User selected One'] }) } }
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
      mode: options.mode ?? 'basic', tools: [tool, ...children], maxTurns: 4, compaction: false,
    }).createSession({
      ...grant === false ? {} : { experimentalPrograms: [{ tool: tool.name, allow: [...grant], maxCalls: 10 }] },
      ...options.session,
    })
    const response = await session.run('Start.', { ...options.signal ? { signal: options.signal } : {}, onEvent(event: RuntimeAgentRunEvent) {
      if (event.type === 'tool-result') outputs.push(event.output)
    } })
    if (options.session?.runtimeLimits?.maxTurnDurationMs) expect(response.stopReason).toBe('completed')
    options.checkRounds?.(round)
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
    expect(outputs).toContainEqual(expect.objectContaining({ isError: false, value: { result: { value: 42 }, toolsUsed: [{ name: "double", calls: 1, failed: 0 }] } }))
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
    expect(outputs).toContainEqual(expect.objectContaining({ isError: true, error: expect.objectContaining({
      code: 'PROGRAM_FAILED', message: 'boom\n{"toolsUsed":[]}',
    }) }))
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

  it('bounds usage rows while preserving totals for a large granted catalog', async () => {
    const catalog = Array.from({ length: 130 }, (_, index) => ({ name: `tool_${index}` }))
    catalog[0]!.name = '(not granted)'
    const { bridge, counts } = countedBridge({
      async call() { return { ok: true, value: 1, schema: 'unchecked' } },
      load() { throw Error('unexpected load') },
    }, catalog)
    for (const tool of catalog) await bridge.call(tool.name, {})
    await bridge.call('missing', {})
    expect(counts.size).toBe(128)
    expect(counts.get('(not granted)')).toEqual({ name: '(not granted)', calls: 1, failed: 0 })
    expect([...counts.values()]).toContainEqual({ bucket: 'other-granted', calls: 4, failed: 0 })
    expect([...counts.values()]).toContainEqual({ bucket: 'not-granted', calls: 1, failed: 0 })
    expect([...counts.values()].reduce((total, row) => total + row.calls, 0)).toBe(131)
  })

  it('returns captured logs next to the result', async () => {
    const executor = fakeExecutor(async () => ({ logs: ['a', 'b'], result: true }))
    const outputs = await runCode(createCodeModeTool({ executor }), 'return true')
    expect(outputs).toContainEqual(expect.objectContaining({ value: { result: true, logs: ['a', 'b'], toolsUsed: [] } }))
  })

  it('retains usage and bounded logs on a guest error', async () => {
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor(), limits: { maxLogBytes: 9 } })
    const code = 'console.info("ok");console.warn("x");console.error("界");await tools.double({n: 1});await tools.denied({})'
    const out = await runCode(tool, code)
    // A failed program stays a failed tool call; the diagnostics ride in the model-facing message.
    const failure = out.find(entry => (entry as { isError?: boolean }).isError) as
      { error: { code: string; message: string } } | undefined
    expect(failure?.error.code).toBe('PROGRAM_FAILED')
    const [summary, details] = failure!.error.message.split('\n')
    expect(summary).toContain('PROGRAM_TOOL_NOT_ALLOWED')
    expect(JSON.parse(details!)).toEqual({
      logs: ['ok', 'warn: x'], logsDropped: { entries: 1, bytes: 10 },
      toolsUsed: [{ name: 'double', calls: 1, failed: 0 }, { bucket: 'not-granted', calls: 1, failed: 1 }],
    })
  })

  it('spills the rendered envelope through the core store', async () => {
    const store = createMemorySpillStore()
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor() })
    const out = await runCode({ ...tool, maxOutputTokens: 20 }, 'console.log("seen"); return "x".repeat(4000)',
      { session: { spillStore: store } })
    expect(text(out)).toContain('read_tool_output')
    const record = out[0] as { meta: { outputSpilled: { locator: string } } }
    const saved = await store.read(record.meta.outputSpilled.locator, { offset: 0, limit: 8000 })
    expect(JSON.parse(saved!.text)).toEqual({ result: 'x'.repeat(4000), logs: ['seen'], toolsUsed: [] })
  })

  it('lets post-policy replace the complete outer output', async () => {
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor() })
    const out = await runCode(tool, 'console.log("secret");return "secret"', { session: {
      interceptors: [{ name: 'redact', async after() {
        return { kind: 'replace', content: [{ type: 'text', text: 'redacted' }] }
      } }],
    } })
    expect(text(out)).toContain('redacted')
    expect(text(out)).not.toContain('secret')
  })

  it('validates options eagerly', () => {
    for (const key of ['wallMs', 'cpuMs'] as const) {
      expect(resolveCodeModeLimits({ [key]: 2_147_483_647 })[key]).toBe(2_147_483_647)
      expect(() => resolveCodeModeLimits({ [key]: 2_147_483_648 })).toThrow(RangeError)
    }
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
    expect(outputs).toContainEqual(expect.objectContaining({ isError: false, value: { result: [4, 8, 2], toolsUsed: [{ name: "double", calls: 3, failed: 0 }] } }))
  }, 20_000)

  it.each(['sync', 'async'] as const)('supports quoted names in %s mode', async mode => {
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor({ mode }) })
    const code = (mode === 'sync' ? 'return ' : 'return await ') + "tools['a-b']({n: 3})"
    const outputs = await runCode(tool, code, { tools: [{ ...double, name: 'a-b' }] })
    expect(outputs).toContainEqual(expect.objectContaining({ value: { result: { value: 6 }, toolsUsed: [{ name: 'a-b', calls: 1, failed: 0 }] } }))
  }, 20_000)

  it('exposes the granted catalog as TOOLS', async () => {
    const outputs = await runCode(createCodeModeTool({ executor: createQuickJsCodeExecutor() }), 'return TOOLS.map(tool => tool.name)')
    expect(outputs).toContainEqual(expect.objectContaining({ value: { result: ['double'], toolsUsed: [] } }))
  }, 20_000)

  it('fails closed when QuickJS is not installed', async () => {
    const executor = createQuickJsCodeExecutor({ quickjsEntry: '/nonexistent/quickjs-emscripten/index.mjs' })
    const outputs = await runCode(createCodeModeTool({ executor }), 'return 1')
    expect(text(outputs)).toContain('EXECUTOR_UNAVAILABLE')
  })

  it('stops a CPU loop with the guest CPU limit', async () => {
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor(), limits: { cpuMs: 100 } })
    const outputs = await runCode(tool, 'for (;;) {}')
    expect(text(outputs)).toContain('PROGRAM_FAILED')
  }, 20_000)

  it('reports an interruption in a user prelude as a prelude failure', async () => {
    const tool = createCodeModeTool({
      executor: createQuickJsCodeExecutor(), prelude: 'for (;;) {}', limits: { cpuMs: 100 },
    })
    const outputs = await runCode(tool, 'return 42')
    expect(text(outputs)).toContain('PRELUDE_FAILED')
  }, 20_000)

  it('excludes child approval from the executor, tool and scheduler deadlines', async () => {
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor(), limits: { wallMs: 1200 } })
    let asked = false
    const out = await runCode({ ...tool, timeoutMs: 1500 }, 'return await tools.double({ n: 3 })', { session: {
      runtimeLimits: { maxToolDurationMs: 1500 },
      interceptors: [{ name: 'ask', async before(call) {
        return call.toolName === 'double' ? { kind: 'ask' } : { kind: 'allow' }
      } }],
      approvals: { async request(_request, signal) {
        asked = true
        await new Promise(resolve => setTimeout(resolve, 2200))
        return signal?.aborted ? 'abort' : 'allow'
      } },
    } })
    expect(asked).toBe(true)
    expect(out).toContainEqual(expect.objectContaining({ value: {
      result: { value: 6 }, toolsUsed: [{ name: 'double', calls: 1, failed: 0 }],
    } }))
  })
  it.each([{ direct: false, wallMs: 1200 }, { direct: false, wallMs: 4500 }, { direct: true, wallMs: 4500 }])(
    'allows a 2200ms user-input wait with a 1500ms tool deadline (direct=$direct, wallMs=$wallMs)', async ({ direct, wallMs }) => {
      const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor(), limits: { wallMs } })
      const questions = [{ id: 'pick', header: 'Pick', question: 'Choose one', options: [
        { label: 'One', description: 'First' }, { label: 'Two', description: 'Second' },
      ] }]
      const answer = { answers: { pick: { answers: ['One'] } } }
      const code = 'return await tools.request_user_input(' + JSON.stringify({ questions }) + ')'
      const out = await runCode({ ...tool, timeoutMs: 1500 }, code, {
        ...direct ? { directCall: { name: 'request_user_input', args: { questions } } } : {},
        grant: ['request_user_input'], mode: 'deep-human-in-loop', session: {
          runtimeLimits: { maxTurnDurationMs: 1500, maxToolDurationMs: 1500, userInputTimeoutMs: 6500 },
          userInput: { async request() {
            await new Promise(resolve => setTimeout(resolve, 2200))
            return answer
          } },
        },
      })
      expect(out[0]).toMatchObject({ isError: false, value: direct ? answer : {
        result: answer, toolsUsed: [{ name: 'request_user_input', calls: 1, failed: 0 }],
      } })
    })

  it.each(['tool', 'scheduler'] as const)('still enforces the %s deadline on a slow program', async limit => {
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor(), limits: { wallMs: 2000 } })
    const out = await runCode({ ...tool, ...limit === 'tool' ? { timeoutMs: 400 } : {} },
      'return await tools.slow({ ms: 1500 })', { tools: [slow],
        session: { runtimeLimits: limit === 'scheduler' ? { maxToolDurationMs: 400 } : {} } })
    expect(out[0]).toMatchObject({ isError: true, error: { code: 'TOOL_TIMEOUT' } })
  })

  it('keeps the declared timeout of a direct tool', async () => {
    const out = await runCode({ ...slow, timeoutMs: 20 }, '', {
      tools: [], grant: false, directCall: { name: 'slow', args: { ms: 200 } },
    })
    expect(out[0]).toMatchObject({ isError: true, error: { code: 'TOOL_TIMEOUT' } })
  })

  it('propagates caller cancellation while the program waits for approval', async () => {
    const tool = createCodeModeTool({ executor: createQuickJsCodeExecutor() })
    const controller = new AbortController()
    let cancelled = false
    // The abort lands as soon as approval is requested, so the deadline only has to
    // outlast the QuickJS worker boot, which passes 400ms under a parallel run.
    const pending = runCode({ ...tool, timeoutMs: 5_000 }, 'return await tools.double({ n: 3 })', {
      signal: controller.signal, session: {
        interceptors: [{ name: 'ask', async before(call) {
          return call.toolName === 'double' ? { kind: 'ask' } : { kind: 'allow' }
        } }],
        approvals: { async request(_request, signal) {
          const answer = new Promise<'abort'>(resolve => signal!.addEventListener('abort', () => {
            cancelled = true
            resolve('abort')
          }, { once: true }))
          queueMicrotask(() => controller.abort())
          return answer
        } },
      },
    })
    await expect(pending).rejects.toMatchObject({ report: { status: 'aborted' } })
    expect(cancelled).toBe(true)
  })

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
    expect(outputs).toContainEqual(expect.objectContaining({ isError: false, value: { result: expected, toolsUsed: [] } }))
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

  it.each(['async', 'sync'] as const)('shows %s syntax on every model-facing surface', mode => {
    const executor = createQuickJsCodeExecutor({ mode })
    const direct = mode === 'sync'
    const tool = createCodeModeTool({ executor })
    const context = tool.experimentalProgramContext?.([descriptor])
    const call = (direct ? '' : 'await ') + 'tools.name(args)'
    expect(executor.callStyle).toBe(direct ? 'direct' : 'await')
    expect(tool.description).toContain(call)
    expect(tool.description.split('\n').length).toBeLessThanOrEqual(10)
    expect(tool.description).toContain('first return a small sample')
    expect(tool.description).toContain('count inside the program')
    expect(tool.parameters).toMatchObject({ properties: { code: { description: expect.stringContaining(call) } } })
    expect(context).toContain('with ' + call)
    expect(context).toContain(direct ? '): Record<string, number>;' : '): Promise<Record<string, number>>;')
    if (direct) expect([tool.description, JSON.stringify(tool.parameters), context].join(' ')).not.toMatch(/await|async|Promise/u)
    expect(createCodeModeTool({ executor, description: 'Custom' }).description).toBe('Custom')
  })

  it.each(['await', 'direct'] as const)('budgets the unknown output hint with its %s declaration', callStyle => {
    const tools = [{ ...descriptor, output: 'unsupported' as const }]
    const block = renderCodeModeTypes(tools, { callStyle })
    const type = callStyle === 'await' ? 'Promise<unknown>' : 'unknown'
    expect(block).toContain(type + '; /* output shape unknown: inspect a sample first */')
    expect(renderCodeModeTypes(tools, { callStyle, maxBytes: Buffer.byteLength(block) - 1 })).toContain('Omitted')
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

it.each(['wallMs', 'cpuMs'])('rejects direct executor %s overflow before worker startup', async key => {
  let started = 0
  const executor = createQuickJsCodeExecutor({ observer: { workerStarted() { started++ } } })
  const result = await executor.execute({ code: 'return 1', catalog: [], signal: new AbortController().signal,
    limits: { ...DEFAULT_CODE_MODE_LIMITS, [key]: 2 ** 31 } }, {
    call() { throw Error('unexpected call') }, load() { throw Error('unexpected load') },
  })
  expect(result.error?.code).toBe('INVALID_EXECUTOR_CONFIG')
  expect(started).toBe(0)
})

it('excludes a custom nested awaitsPerson tool from the turn budget', async () => {
  const tool = createCodeModeTool({ executor: fakeExecutor(async (_request, bridge) => {
    const answer = await bridge.call('pause', { ms: 650 })
    return { result: answer.ok, logs: [] }
  }) })
  await runCode(tool, 'return true', { tools: [{ ...slow, name: 'pause', awaitsPerson: true }],
    mode: 'deep-human-in-loop', session: { runtimeLimits: { maxTurnDurationMs: 400 },
      userInput: { async request() { return 'abort' } } } })
})

it('records the program result and ends the turn when nested user input aborts', async () => {
  const questions = [{ id: 'pick', header: 'Pick', question: 'Choose one', options: [
    { label: 'One', description: 'First' }, { label: 'Two', description: 'Second' },
  ] }]
  const executor = fakeExecutor(async (_request, bridge) => {
    const child = await bridge.call('request_user_input', { questions })
    return { logs: [], result: child.ok ? child.value : child.code }
  })
  const outputs = await runCode(createCodeModeTool({ executor }), 'return answer', {
    grant: ['request_user_input'], mode: 'deep-human-in-loop', session: { userInput: { async request() { return 'abort' } } },
    checkRounds: rounds => expect(rounds).toBe(1),
  })
  expect(outputs).toMatchObject([{ isError: false, concludesTurn: true, value: { result: { aborted: true } } }])
})

it('marks only the custom human tool body as waiting', async () => {
  let waiting = false
  const seen: boolean[] = []
  const executor = fakeExecutor(async (request, bridge) => {
    const dispose = request.waits!(active => { waiting = active })
    try { await bridge.call('person', {}); return { logs: [], result: true } }
    finally { dispose() }
  })
  await runCode(createCodeModeTool({ executor }), 'return true', {
    tools: [{ ...double, name: 'person', awaitsPerson: true, execute() { seen.push(waiting); return 1 } }],
    session: { interceptors: [{ name: 'observe', async around(call, next) {
      if (!call.parentCallId) return next()
      seen.push(waiting)
      const result = await next()
      seen.push(waiting)
      return result
    } }] },
  })
  expect(seen).toEqual([false, true, false])
})

it('fills omitted limits for direct QuickJS execution', async () => {
  const { memoryBytes: _memory, ...limits } = DEFAULT_CODE_MODE_LIMITS
  const result = await createQuickJsCodeExecutor().execute({ code: 'return 42', catalog: [],
    limits: limits as CodeModeRequest['limits'], signal: new AbortController().signal }, {
    call() { throw Error('unexpected call') }, load() { throw Error('unexpected load') },
  })
  expect(result).toMatchObject({ result: 42 })
})
