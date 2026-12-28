import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, it } from 'vitest'

const packages = [
  'core', 'mcp', 'sandbox', 'protocol-anthropic-messages', 'protocol-gemini-interactions',
  'protocol-openai-chat-completions', 'protocol-responses',
]

it.each(['edge-light', 'workerd'])('keeps Node loaders under --conditions=%s', condition => {
  for (const slug of packages) {
    const cwd = resolve('packages', slug)
    const manifest = JSON.parse(readFileSync(resolve(cwd, 'package.json'), 'utf8'))
    const entries = Object.keys(manifest.exports).filter(key => manifest.exports[key][condition])
    expect(entries.length).toBeGreaterThan(0)
    const names = entries.map(key => manifest.name + key.slice(1))
    const output = execFileSync(process.execPath, [
      '--conditions=' + condition, '--input-type=module', '--eval',
      'for (const name of process.argv.slice(1)) console.log(import.meta.resolve(name))', ...names,
    ], { cwd, encoding: 'utf8' })
    for (const url of output.trim().split('\n')) expect(url).toContain('/dist-node/')
  }
})
