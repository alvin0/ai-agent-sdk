import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import {
  MAX_EVENT_BYTES, redactInlineSecrets, sanitizeObservationData, sanitizeObservationEvent, serializedEventBytes,
} from '../../packages/core/src/observation/privacy.ts'

const options = { content: 'none' as const, redactors: [], includeErrorStacks: false }

describe('observation key privacy', () => {
  it.each([
    ['APIKey=x', 'APIKey=[REDACTED]'],
    ['Bearer x', 'Bearer [REDACTED]'],
    ['\ud800\u0000😀ordinary', '\ud800\u0000😀ordinary'],
    ['Authorization:Bearer abc', 'Authorization=[REDACTED] [REDACTED]'],
    ['BeArEr\u00a0a._~+/=-; Api_Key\ufeff:\u202fabc', 'BeArEr [REDACTED]; Api_Key=[REDACTED]'],
    ['xBearer abc _password=raw', 'xBearer abc _password=raw'],
    ['éBearer abc 𐐀password=raw', 'éBearer [REDACTED] 𐐀password=[REDACTED]'],
    ['api-Key:value \u0131d-token=value', 'api-Key:value \u0131d-token=value'],
    ['Bearer\u0085abc password=\u0085abc', 'Bearer\u0085abc password=[REDACTED]'],
    ['api-key: , password:\u2028;', 'api-key: , password:\u2028;'],
    ['\ud800password=\udc00; Bearer abc\ud800', '\ud800password=[REDACTED]; Bearer [REDACTED]\ud800'],
  ])('preserves inline credential redaction for %j', (input, expected) => {
    expect(redactInlineSecrets(input)).toBe(expected)
  })

  it('redacts long credentials across keyword, whitespace, value and surrogate window boundaries', () => {
    const preceding = 'x'.repeat(8_187) + ' \ud800'
    const space = '\ufeff'.repeat(70_000)
    const bearer = 'a._~+/=-'.repeat(16_000)
    const named = '\udc00'.repeat(100_000)
    const input = preceding + 'Authorization:Bearer' + space + bearer
      + '; Proxy-Authorization' + space + ':' + space + named + ', proxy-api-key:raw'
    const expected = preceding + 'Authorization=[REDACTED] [REDACTED]'
      + '; Proxy-Authorization=[REDACTED], proxy-api-key=[REDACTED]'
    expect(redactInlineSecrets(input)).toBe(expected)
  })

  it('keeps both redaction passes exact across distant credentials and punctuation', () => {
    const gap = '\ud800' + 'summary: ordinary note. '.repeat(3_000) + '\udc00'
    const whitespace = '\ufeff'.repeat(9_000)
    const first = 'Authorization:Bearer fixture,'
    const firstRedacted = 'Authorization=[REDACTED] [REDACTED],'
    const second = 'Proxy-Authorization' + whitespace + '=' + whitespace + '\udc00private'
    expect(redactInlineSecrets(first + gap + second))
      .toBe(firstRedacted + gap + 'Proxy-Authorization=[REDACTED]')
    expect(redactInlineSecrets(first + gap + ' _Password=unchanged; xBearer unchanged'))
      .toBe(firstRedacted + gap + ' _Password=unchanged; xBearer unchanged')
    expect(redactInlineSecrets(first + gap)).toBe(firstRedacted + gap)
  })

  it('preserves both long redaction passes without comma or semicolon separators', () => {
    const prose = 'notes summary: ordinary status. '.repeat(3_000)
    expect(redactInlineSecrets('Password: agent ' + prose)).toBe('Password=[REDACTED] ' + prose)
    expect(redactInlineSecrets('Bearer agent ' + prose)).toBe('Bearer [REDACTED] ' + prose)
    expect(redactInlineSecrets('Authorization:Bearer agent ' + prose + ' Proxy-Authorization\ufeff=\udc00private'))
      .toBe('Authorization=[REDACTED] [REDACTED] ' + prose + ' Proxy-Authorization=[REDACTED]')
    expect(redactInlineSecrets('Bearer agent ' + prose + ' _Password=unchanged xBearer unchanged'))
      .toBe('Bearer [REDACTED] ' + prose + ' _Password=unchanged xBearer unchanged')
  })

  it('retains every Rust credential name after the long-input preflight', () => {
    const policy = readFileSync(new URL('../../rust/core/src/observation_keys/redaction.rs', import.meta.url), 'utf8')
    const declaration = /const CREDENTIAL_NAMES: \[[^\r\n]+; (\d+)\] = \[([\s\S]+?)\n\];/.exec(policy)
    expect(declaration).not.toBeNull()
    const entries = [...(declaration?.[2] ?? '').matchAll(/\(b"([a-z]+)", b"([a-z]*)"\)/g)]
    expect(entries).toHaveLength(Number(declaration?.[1]))
    expect(entries.length).toBeGreaterThan(0)
    const whitespace = '\u0009\u000a\u000b\u000c\u000d\u0020\u00a0\u1680'
      + '\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200a'
      + '\u2028\u2029\u202f\u205f\u3000\ufeff'
    const prefix = 'summary: ordinary note. '.repeat(3_000)
    for (const [, head, tail] of entries) {
      for (const separator of tail ? ['', '-', '_'] : ['']) {
        const name = (head + separator + tail).toUpperCase()
        expect(redactInlineSecrets(prefix + name + whitespace + ':' + whitespace + 'private'))
          .toBe(prefix + name + '=[REDACTED]')
      }
    }
    expect(redactInlineSecrets(prefix + 'BEARER\u202fprivate')).toBe(prefix + 'BEARER [REDACTED]')
    expect(redactInlineSecrets(prefix + '_Password:private xBearer private'))
      .toBe(prefix + '_Password:private xBearer private')
    expect(redactInlineSecrets(prefix + '\ud800Authorization:Bearer private; id_token=\udc00'))
      .toBe(prefix + '\ud800Authorization=[REDACTED] [REDACTED]; id_token=[REDACTED]')
  })

  it('keeps getter order, Unicode key normalization, and exact lowercased header matching', () => {
    const reads: string[] = []
    const makeGetter = (name: string, result: string) => ({
      enumerable: true,
      get() { reads.push(name); return result },
    })
    const headers = Object.defineProperties({}, {
      'User-Agent': makeGetter('safe header', 'fixture'),
      'User_Agent': makeGetter('unsafe header', 'hidden'),
      Authorization: makeGetter('auth header', 'hidden'),
    })
    const data = Object.defineProperties({ H_eaders: headers }, {
      'Api-Key': makeGetter('secret', 'hidden'),
      't.e.x.t': makeGetter('content', 'hidden'),
      'ordinary': makeGetter('ordinary', 'password\u202f=\u202fhidden'),
    })
    expect(sanitizeObservationData(data, options)).toEqual({
      'Api-Key': '[REDACTED]',
      ordinary: 'password=[REDACTED]',
      H_eaders: { 'User-Agent': 'fixture', 'User_Agent': '[REDACTED]', Authorization: '[REDACTED]' },
    })
    expect(reads).toEqual(['safe header', 'secret', 'content', 'ordinary'])
  })

  it('classifies the original overlong key before publishing its truncated name', () => {
    const key = 'x'.repeat(1024) + 'password'
    expect(sanitizeObservationData({ [key]: 'hidden' }, options)).toEqual({
      [key.slice(0, 128)]: '[REDACTED]', 'observability.truncated': true,
    })
  })

  it('keeps the UTF-8 byte budget, trimming keys in the original order', () => {
    const rows = Array.from({ length: 32 }, (_, index) => ['field' + index, '界'.repeat(2048)])
    const input = {
      schemaVersion: 1, eventId: '1'.repeat(32), sequence: 1,
      name: 'sdk.log', phase: 'point', priority: 'normal', occurredAt: '2026-01-01T00:00:00.000Z',
      monotonicMs: 0,
      resource: { sdkName: 'ai-agent-sdk', sdkVersion: '0.1.18', runtime: 'node' },
      correlation: { traceId: '1'.repeat(32), spanId: '1'.repeat(16), parentSpanId: null, runId: 'fixture' },
      data: Object.fromEntries(rows),
    }
    const event = sanitizeObservationEvent(input, options)
    expect(serializedEventBytes(event)).toBeLessThanOrEqual(MAX_EVENT_BYTES)
    expect(event.data['observability.truncated']).toBe(true)
    expect(Object.keys(event.data)).toEqual([
      ...Array.from({ length: 10 }, (_, i) => 'field' + i), 'observability.truncated',
    ])
  })
})
