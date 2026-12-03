import { cpSync, existsSync, mkdirSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { workspace } from '../rust-build/common.mts'

export const packedCoreId = '@alvin0/ai-agent-sdk-core'

export interface PackedProtocol {
  readonly slug: string
  readonly id: string
  readonly driver: string
  readonly method: string
}

export const packedProtocols: readonly PackedProtocol[] = [
  { slug: 'protocol-anthropic-messages', id: 'anthropic-messages', driver: 'AnthropicStream', method: 'opened' },
  { slug: 'protocol-responses', id: 'openai-responses', driver: 'ResponsesStream', method: 'open' },
  { slug: 'protocol-gemini-interactions', id: 'gemini-interactions', driver: 'GeminiStream', method: 'nextIndex' },
  {
    slug: 'protocol-openai-chat-completions', id: 'openai-chat-completions',
    driver: 'ChatStreamPolicy', method: 'followChoice',
  },
]

export function packedProtocolId(protocol: PackedProtocol): string {
  return `@alvin0/ai-agent-sdk-${protocol.slug}`
}

/** Stage the public wire fixture and diagnostics, including when the install is in a parent directory. */
export function stagePackedProtocolEvidence(
  directory: string, protocol: PackedProtocol, installedAt = directory,
): void {
  mkdirSync(directory, { recursive: true })
  const fixture = join(workspace, 'packages', protocol.slug, 'fixtures', 'shared', 'smoke.mjs')
  cpSync(fixture, join(directory, 'fixture.mjs'))
  cpSync(join(workspace, 'scripts', 'fixtures', 'packed-protocol'), directory, { recursive: true })
  for (const [kind, packageId] of [['wire', packedProtocolId(protocol)], ['core', packedCoreId]] as const) {
    const binding = join(installedAt, 'node_modules', packageId, 'dist/internal/rust-runtime/index.js')
    const path = relative(directory, binding).replaceAll('\\', '/')
    const specifier = path.startsWith('.') ? path : './' + path
    const source = existsSync(binding) ? `export * from ${JSON.stringify(specifier)}\n` : 'export {}\n'
    writeFileSync(join(directory, `${kind}-binding.mjs`), source)
  }
  const config = [
    `export const driver = ${JSON.stringify(protocol.driver)}`,
    `export const method = ${JSON.stringify(protocol.method)}`,
    '',
  ].join('\n')
  writeFileSync(join(directory, 'probe-config.mjs'), config)
}

export type PackedBackend = 'native' | 'wasm' | 'typescript'

interface ExpectedBackends {
  readonly wire?: PackedBackend | undefined
  readonly core?: PackedBackend | undefined
}

export function assertPackedProtocolEvidence(
  protocol: PackedProtocol, value: unknown, runtime: string, backends: ExpectedBackends = {},
): void {
  const result = value as Record<string, unknown>
  if (result.protocol !== protocol.id || result.model !== 'packed-model'
    || result.inputTokens !== 6 || result.outputTokens !== 2 || result.totalTokens !== 12
    || result.buffer !== 'undefined' || result.process !== 'undefined') {
    throw new Error(`${runtime} fixture returned invalid evidence: ${JSON.stringify(result)}`)
  }
  assertBackend(result, runtime, backends.wire, backends.core ?? backends.wire)
}

function assertBackend(
  result: Record<string, unknown>, runtime: string, wire?: PackedBackend, core?: PackedBackend,
): void {
  if (wire !== undefined && result.wireBackend !== wire) {
    throw new Error(`${runtime} returned wire backend ${String(result.wireBackend)}, expected ${wire}`)
  }
  if (core !== undefined && result.coreBackend !== core) {
    throw new Error(`${runtime} returned core backend ${String(result.coreBackend)}, expected ${core}`)
  }
  const calls = result.wireCalls
  const usedWire = typeof calls === 'number' && Number.isSafeInteger(calls) && calls > 0
  if (result.wireBackend === 'typescript' ? calls !== 0 : !usedWire) {
    throw new Error(`${runtime} did not dispatch to ${String(result.wireBackend)} as expected: ${String(calls)} calls`)
  }
}
