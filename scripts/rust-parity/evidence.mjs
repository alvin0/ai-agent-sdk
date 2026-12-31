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

// Compile imports of the declaring types as well as free functions and constants.
// A field is not an associated function, and callbacks using impl Fn have no single
// function-pointer type. Check their exact member anchors in the public rustdoc.
function declaration(item) {
  const parts = item.split('::')
  const member = /[A-Z]\w*::[a-z]\w*$/.test(item) ? parts.pop() : undefined
  return { owner: parts.join('::'), member }
}

export function checkDocumented(root, items) {
  const pages = new Map()
  for (const item of items) {
    const { owner, member } = declaration(item)
    if (!pages.has(owner)) {
      const path = owner.split('::')
      const name = path.pop()
      const dir = resolve(root, ...path)
      const page = readdirSync(dir).find(file => file.endsWith(`.${name}.html`))
      if (!page) throw new Error(`Undocumented or hidden item ${item}`)
      pages.set(owner, readFileSync(resolve(dir, page), 'utf8'))
    }
    const page = pages.get(owner)
    if (member && !['method', 'tymethod', 'structfield'].some(kind => page.includes(`id="${kind}.${member}"`))) {
      throw new Error(`Undocumented or hidden member ${item}`)
    }
  }
}

export function checkPublic(library, items, mapped) {
  compile(library, [...new Set([...items, ...mapped.map(item => declaration(item).owner)])])
  const target = resolve(dirname(library), '../..')
  const features = ['provider-http-codecs', 'http2', 'companion-mcp', 'companion-a2a',
    'companion-sandbox', 'code-mode-quickjs']
  execFileSync('cargo', ['doc', '--locked', '--no-deps', '--target-dir', target,
    '-p', 'ai-agent-sdk', '--features', features.join(',')], { stdio: 'inherit' })
  const root = resolve(target, 'doc/ai_agent_sdk')
  checkDocumented(root, new Set([...items, ...mapped]))
  return root
}
