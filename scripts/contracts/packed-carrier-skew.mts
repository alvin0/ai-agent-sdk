import assert from 'node:assert/strict'
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { nativePrefix } from '../rust-build/common.mts'

interface ReportedRevision {
  readonly domain: string
  readonly revision: number
}

export function stagePackedCarrierSkew(consumer: string): (reported?: ReportedRevision) => void {
  const scope = join(consumer, 'node_modules', '@alvin0')
  const carriers = readdirSync(scope).filter(name => `@alvin0/${name}`.startsWith(nativePrefix))
  assert.equal(carriers.length, 1, 'expected one native carrier in the packed consumer')
  const folder = join(scope, carriers[0]!)
  const manifestPath = join(folder, 'package.json')
  const manifest = JSON.parse(readFileSync(manifestPath, 'utf8')) as { exports: string }
  const wrapper = join(folder, 'skew.cjs')
  const original = `const addon = require(${JSON.stringify(manifest.exports)})\nmodule.exports = { ...addon }\n`
  // Keep the npm version and the native methods intact while changing the handshake.
  writeFileSync(manifestPath, JSON.stringify({ ...manifest, exports: './skew.cjs' }))
  return (reported) => {
    const override = reported === undefined ? 'delete module.exports.nativeSdkAbi' : [
      'module.exports.nativeSdkAbi = domain =>',
      `  domain === ${JSON.stringify(reported.domain)} ? ${reported.revision} : addon.nativeSdkAbi(domain)`,
    ].join('\n')
    writeFileSync(wrapper, `${original}${override}\n`)
  }
}
