import { describe, expect, it, vi } from 'vitest'
import { parseRawArguments } from '../../packages/core/src/agent/tool/pipeline-support.ts'

describe('tool argument materialization', () => {
  it('matches host values for valid UTF-16 JSON across scalar and container positions', () => {
    const atoms = [
      '-0', '1e9999', '-1e9999', '9007199254740993', '5e-324', 'null', 'true', 'false',
      '"\\ud800"', '"\\udc00"', '"\\ud83d\\ude42"', `"${String.fromCharCode(0xd800)}"`,
    ]
    for (const first of atoms) {
      for (const second of atoms) {
        const json = `{"2":${first},"1":${second},"__proto__":{\"polluted\":true},"rows":[${first},${second}],"2":${second}}`
        const result = parseRawArguments(`\ufeff\u2028${json}\u00a0\t`)
        expect(result).toEqual({ ok: true, value: JSON.parse(json) })
        if (result.ok) {
          expect(Object.getPrototypeOf(result.value)).toBe(Object.prototype)
          expect(Object.hasOwn(result.value as object, '__proto__')).toBe(true)
        }
      }
    }
    for (const input of ['', ' \ufeff\u2028\u00a0', '\ufeff{}']) {
      expect(parseRawArguments(input)).toEqual({ ok: true, value: {} })
    }
  })

  it('keeps malformed JSON diagnostics after trimming and never accepts a truncated value', () => {
    const json = '{"rows":[-0,1.2e7,{"value":"word\\u00e0"}],"last":true}'
    for (let end = 1; end < json.length; end++) {
      const prefix = json.slice(0, end)
      let diagnostic: string | undefined
      try {
        JSON.parse(prefix)
      } catch (error) {
        if (error instanceof SyntaxError) diagnostic = error.message
      }
      expect(diagnostic).toBeDefined()
      expect(parseRawArguments(`\ufeff${prefix}\u00a0`)).toEqual({
        ok: false, message: `arguments were not valid JSON: ${diagnostic}`,
      })
    }
  })

  it('retains individual string token materialization when JSON.parse is replaced', () => {
    const parse = vi.spyOn(JSON, 'parse')
    try {
      expect(parseRawArguments('{"value":"host"}')).toEqual({ ok: true, value: { value: 'host' } })
      expect(parse.mock.calls).toEqual([['"value"'], ['"host"']])
    } finally {
      parse.mockRestore()
    }
  })
})
