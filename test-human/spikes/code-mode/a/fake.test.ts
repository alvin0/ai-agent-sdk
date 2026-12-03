import type { CodeModeExecutor } from './executor.ts'

// TEST ONLY. Host evaluation has no isolation. Only allow the single trusted fixture below.
export const fakeCode = "/*native*/return (await callTool('read_rows', { page: 6 })).id"
export const fake: CodeModeExecutor = {
  id: 'test-only',
  async execute(request, bridge) {
    if (request.code !== fakeCode) throw Error('unexpected fixture source')
    const callTool = async (name, args) => {
      const reply = await bridge.call(name, args)
      if (!reply.ok) throw Error(reply.code)
      return reply.value
    }
    const run = new Function('callTool', 'return (async () => {' + request.code + '\n})()')
    return { result: await run(callTool), logs: [] }
  },
}
