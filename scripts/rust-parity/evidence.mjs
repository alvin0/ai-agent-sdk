import { execFileSync, spawnSync } from 'node:child_process'
import { readFileSync, readdirSync } from 'node:fs'
import { dirname, resolve } from 'node:path'

function publicTest(name) {
  const [target] = name.split('::')
  if (!/^consumer\/\w+$/.test(target)) return false
  const source = readFileSync(`rust/consumer/tests/${target.slice(9)}.rs`, 'utf8')
  return !/\b(?:core\s*::|ai_agent_sdk_core\b|TokioHost\b)/.test(source)
}

export function consumer() {
  const result = spawnSync('python3', ['scripts/check-rust-test-targets.py', '--parity'], {
    encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
  })
  if (result.error) throw result.error
  if (result.status !== 0) {
    process.stdout.write(result.stdout)
    process.stderr.write(result.stderr)
    throw new Error('Consumer test run failed')
  }
  const lines = result.stdout.trim().split('\n')
  const { library, passed } = JSON.parse(lines.pop())
  console.log(lines.join('\n'))
  if (!passed.length) throw new Error('No named tests executed')
  return { library, passed: new Set(passed.filter(publicTest)) }
}

function probe(item, index) {
  if (!/^[a-zA-Z_]\w*(?:::\w+)*$/.test(item)) throw new Error(`Invalid Rust path ${item}`)
  if (/[A-Z]\w*::[a-z]/.test(item)) return `pub fn member${index}() { let _ = ai_agent_sdk::${item}; }`
  return `pub mod item${index} { pub use ai_agent_sdk::${item}; }`
}

export function compile(library, items) {
  const sources = items.map(probe)
  const args = ['--edition=2024', '--crate-type=lib', '--emit=metadata', '--extern', 'ai_agent_sdk=' + library,
    '-L', 'dependency=' + dirname(library), '-o', '-', '-']
  const result = spawnSync('rustc', args, { input: sources.join('\n'), encoding: 'utf8' })
  if (result.error) throw result.error
  if (result.status !== 0) throw new Error(result.stderr)
}

// Rust visibility alone admits #[doc(hidden)]. Verify the consumer-facing documentation as well.
export function checkPublic(library, items) {
  compile(library, items)
  const target = resolve(dirname(library), '../..')
  execFileSync('cargo', ['doc', '--locked', '--no-deps', '--target-dir', target,
    '-p', 'ai-agent-sdk', '--features', 'provider-http-codecs,http2,companion-mcp,companion-a2a,companion-sandbox,code-mode-quickjs'],
  { stdio: 'inherit' })
  for (const item of items) {
    const path = item.split('::')
    const member = /[A-Z]\w*::[a-z]/.test(item) ? path.pop() : undefined
    const name = path.pop()
    const dir = resolve(target, 'doc/ai_agent_sdk', ...path)
    const page = readdirSync(dir).find(file => file.endsWith(`.${name}.html`))
    if (!page) throw new Error(`Undocumented or hidden item ${item}`)
    if (member && !readFileSync(resolve(dir, page), 'utf8').includes(`id="method.${member}"`)) {
      throw new Error(`Undocumented or hidden method ${item}`)
    }
  }
}
