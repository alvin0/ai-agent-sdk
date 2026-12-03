import { mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { resolve } from 'node:path'
import { execute, nativePrefix, npm, runtimePackages } from './rust-build/common.mts'

const directory = resolve(process.argv[2] ?? 'carrier')
const [file, ...others] = readdirSync(directory).filter(name => name.endsWith('.tgz'))
if (!file || others.length) throw new Error('Expected exactly one native carrier tarball')
const tarball = resolve(directory, file)
const { name } = JSON.parse(execute('tar', ['-xzOf', tarball, 'package/package.json'])) as { name: string }
if (!name.startsWith(nativePrefix)) throw new Error(`Unexpected native carrier ${name}`)
const fixture = mkdtempSync(resolve(tmpdir(), 'sdk-native-fixture-'))

try {
  writeFileSync(resolve(fixture, 'package.json'), '{"private":true}')
  npm(['install', '--ignore-scripts', '--no-package-lock', '--no-audit', '--no-fund', tarball], fixture)
  const markers = Object.fromEntries(runtimePackages.map(({ slug, nativeAbi }) => [slug, nativeAbi]))
  execute(process.execPath, ['-e', [
    'const assert = require("node:assert/strict")',
    'const sdk = require(process.argv[1])',
    'for (const [domain, revision] of Object.entries(JSON.parse(process.argv[2]))) {',
    '  assert.equal(sdk.nativeSdkAbi(domain), revision, domain)',
    '}',
    'assert.equal(new sdk.TurnDriver().advance(0), 1)',
    'assert.equal(new sdk.ResponsesStream(false).open(0), 0)',
    'assert.equal(new sdk.ChatStreamPolicy().followChoice(0), true)',
    'assert.equal(new sdk.AnthropicStream(false).nativeOwner(11), -1)',
    'assert.equal(new sdk.GeminiStream().nextIndex(), 0)',
    'assert.equal(new sdk.A2AStream(1, 1).event(1), 0)',
    'assert.deepEqual(sdk.mcpCatalogPlan(Uint32Array.of(0xffffffff, 0, 1)), Uint32Array.of(0))',
    'assert.equal(sdk.sandboxNarrowAuthority(2, 0), true)',
  ].join('\n'), name, JSON.stringify(markers)], { cwd: fixture })
  console.log(`Verified the installed ${name} Node-API binding`)
} finally {
  rmSync(fixture, { recursive: true, force: true })
}
