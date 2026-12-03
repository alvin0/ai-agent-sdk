import { execFileSync } from 'node:child_process'
import { Worker } from 'node:worker_threads'
import { describe, expect, it, vi } from 'vitest'
import { DEFAULT_CODE_MODE_LIMITS } from '../../packages/code-mode/src/index.ts'
import { createQuickJsCodeExecutor } from '../../packages/code-mode-quickjs/src/index.ts'

it('starts a file-backed worker from an ESM eval entry point', () => {
  const entry = new URL('../../packages/code-mode-quickjs/src/index.ts', import.meta.url).href
  const script = `import { createQuickJsCodeExecutor } from ${JSON.stringify(entry)};
    const request = { code: 'return 5', catalog: [], signal: new AbortController().signal };
    console.log(JSON.stringify(await createQuickJsCodeExecutor().execute(request, {})));`
  const output = execFileSync(process.execPath, ['--input-type=module', '--eval', script], { encoding: 'utf8' })
  expect(JSON.parse(output)).toEqual({ logs: [], result: 5 })
})

describe('sync syntax', () => {
  const executor = createQuickJsCodeExecutor({ mode: 'sync' })
  const run = (code: string) => executor.execute({
    code, catalog: [], limits: DEFAULT_CODE_MODE_LIMITS, signal: new AbortController().signal,
  }, { call() { throw Error('unexpected call') }, load() { throw Error('unexpected load') } })

  it.each([
    'const options = {async: 2, await: 3}; return options.async + options.await',
    'const async = 2; let await = 3; return async + await',
    'const value = {async() { return 5 }}; return value.async()',
  ])('allows synchronous identifiers in %s', async source => {
    expect(await run(source)).toEqual({ logs: [], result: 5 })
  })

  it.each(['await Promise.resolve(5)', 'return await (5)', 'async function f() {}', 'const f = async x => x'])
  ('diagnoses async syntax in %s', async source => {
    expect((await run(source)).error?.code).toBe('PROGRAM_ASYNC_UNSUPPORTED')
  })
})

describe.each(['sync', 'async'] as const)('%s QuickJS source forms', mode => {
  const executor = createQuickJsCodeExecutor({ mode })
  const bridge = { call() { throw Error('unexpected call') }, load() { throw Error('unexpected load') } }
  const run = (code: string, prelude = '') => executor.execute({
    code, prelude, catalog: [], limits: DEFAULT_CODE_MODE_LIMITS, signal: new AbortController().signal,
  }, bridge)
  it.each([
    'let x = 4\n++x', '// helper\nasync () => 5',
    'return sum(2, 3)', 'async () => { return sum(2, 3) }', 'async () => sum(2, 3)',
    'const x = 2; sum(x, 3);', 'const x = 2\nsum(x, 3)',
    'const x = 2; sum(x, 3); // done', 'const x = 2; sum(x, 3) // ; 10',
    'const text = `import("x")`; return text.length - 6',
    ...['js', 'ts', 'javascript', ''].map(lang => '```' + lang + '\nreturn sum(2, 3)\n```'),
  ])('returns the value of %s', async source => {
    expect(await run(source, 'const sum = (a, b) => a + b')).toEqual({ result: 5, logs: [] })
  })
  it.each([
    ['return (', 'PROGRAM_FAILED'], ['import x from "x"', 'PROGRAM_MODULES_UNSUPPORTED'],
    ['const x = `value ${import("x")}`', 'PROGRAM_MODULES_UNSUPPORTED'],
    ['import("x")', 'PROGRAM_MODULES_UNSUPPORTED'], ['require("x")', 'PROGRAM_MODULES_UNSUPPORTED'],
  ])('diagnoses %s', async (source, code) => {
    expect((await run(source)).error?.code).toBe(code)
  })
  it('awaits child calls from successive arrow continuations', async () => {
    const program = 'async () => { const a = await tools.read({}); return a + await tools.read({}) }'
    const out = await executor.execute({ code: program, signal: new AbortController().signal,
      catalog: [], limits: DEFAULT_CODE_MODE_LIMITS }, {
      ...bridge, async call() { return { ok: true, value: 2, schema: 'unchecked' } },
    })
    expect(out).toEqual({ result: 4, logs: [] })
  })

  it('executes the selected wrapper once', async () => {
    expect(await run('console.log("once"); let x = 1\n++x')).toEqual({ logs: ['once'], result: 2 })
  })

  it.each([
    'console.log("body"); Promise.resolve().then(() => console.log("detached")); return 4',
    'async () => { await 0; console.log("body"); Promise.resolve().then(() => console.log("detached")); return 4 }',
  ])('delivers logs only until the returned value settles', async code => {
    expect(await run(code)).toEqual({ logs: ['body'], result: 4 })
  })

  it('preserves NUL in console strings', async () => {
    expect(await run('console.log("a\\u0000b"); return 1')).toEqual({ logs: ['a\0b'], result: 1 })
  })

  it('encodes arrays independently of prelude formatting', async () => {
    expect(await run('return [1, 2]', 'Array.prototype.join = () => "0"')).toEqual({ logs: [], result: [1, 2] })
  })

  it('keeps explicit null and defaults omitted arguments', async () => {
    const prefix = mode === 'sync' ? '' : 'await '
    expect(await executor.execute({ code: `return [${prefix}tools.echo(null), ${prefix}tools.echo()]`,
      signal: new AbortController().signal, catalog: [], limits: DEFAULT_CODE_MODE_LIMITS }, {
      ...bridge, async call(_name, value) { return { ok: true, value, schema: 'unchecked' } },
    })).toEqual({ logs: [], result: [null, {}] })
  })

  it('delivers transport clone failures to the guest', async () => {
    const send = Worker.prototype.postMessage
    const spy = vi.spyOn(Worker.prototype, 'postMessage').mockImplementation(function (this: Worker, message) {
      if (message.ok === true) throw new DOMException('simulated transport failure', 'DataCloneError')
      send.call(this, message)
    })
    try {
      const call = mode === 'sync' ? 'tools.echo()' : 'await tools.echo()'
      const code = `try { ${call} } catch (error) { return String(error.message) }`
      const out = await executor.execute({ code, catalog: [], limits: DEFAULT_CODE_MODE_LIMITS,
        signal: new AbortController().signal }, {
        ...bridge, async call() { return { ok: true, value: 1, schema: 'unchecked' } },
      })
      expect(out.result).toContain('TOOL_RESULT_UNCLONEABLE')
    } finally { spy.mockRestore() }
  })

  it('keeps statement boundaries outside comments', async () => {
    expect((await run('const n = 1 // ; 7')).error?.code).toBe('PROGRAM_NO_RESULT')
    expect((await run('const n = 1 // initialize\nn + 4')).result).toBe(5)
  })

  it('aborts while the wall clock is paused', async () => {
    const controller = new AbortController()
    let unsubscribed = false
    const pending = executor.execute({
      code: 'return 1', catalog: [], limits: DEFAULT_CODE_MODE_LIMITS, signal: controller.signal,
      waits(listener) {
        listener(true)
        queueMicrotask(() => controller.abort())
        return () => { unsubscribed = true }
      },
    }, bridge)
    expect((await pending).error?.code).toBe('TOOL_ABORTED')
    expect(unsubscribed).toBe(true)
  })
  it('distinguishes missing results from explicit null', async () => {
    expect(await run('console.log("seen"); const n = 1')).toEqual({
      logs: ['seen'], error: { code: 'PROGRAM_NO_RESULT', message: expect.stringContaining('return <json>') },
    })
    expect(await run('return null')).toEqual({ logs: [], result: null })
  })
  it.each(['const =', 'throw Error("host helper")', 'Promise.reject(Error("setup"))'])
  ('attributes prelude failure %s', async prelude => {
    expect((await run('return 1', prelude)).error?.code).toBe('PRELUDE_FAILED')
  })
})

it('settles asynchronous prelude setup before the model runs', async () => {
  const executor = createQuickJsCodeExecutor()
  const bridge = { async call() { return { ok: true as const, value: 5, schema: 'unchecked' as const } },
    load() { throw Error('unexpected load') } }
  const request = { code: 'return initialized', catalog: [], limits: DEFAULT_CODE_MODE_LIMITS,
    signal: new AbortController().signal }
  const prelude = 'let initialized; tools.read({}).then(value => { initialized = value })'
  expect(await executor.execute({ ...request, prelude }, bridge)).toEqual({ logs: [], result: 5 })
  expect((await executor.execute({ ...request, prelude: 'Promise.reject(Error("setup"))' }, bridge)).error)
    .toEqual({ code: 'PRELUDE_FAILED', message: 'setup' })
})
