import { execFileSync, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { expect, it } from 'vitest'

const script = fileURLToPath(new URL('../../scripts/plan-npm-release.mts', import.meta.url))
const slugs = [
  'core', 'a2a', 'mcp', 'sandbox', 'protocol-responses', 'protocol-openai-chat-completions',
  'protocol-anthropic-messages', 'protocol-gemini-interactions',
]
const version = '1.0.0'
const repository = 'owner/sdk'

interface Archive {
  readonly name: string
  readonly digest: string
  readonly integrity: string
}

function stageArchives(cwd: string, fixture?: 'missing' | 'legacy' | 'a2a-worker'): Archive[] {
  for (const folder of ['packages/core', 'package/dist-node', 'package/dist-edge', 'package/dist-web', 'artifacts']) {
    mkdirSync(join(cwd, folder), { recursive: true })
  }
  writeFileSync(join(cwd, 'packages/core/package.json'), JSON.stringify({ version }))
  const wasm = Buffer.from('0061736d01000000', 'hex')
  writeFileSync(join(cwd, 'package/dist-web/wasm-bytes.js'), `export default '${wasm.toString('base64')}'\n`)
  return slugs.map(slug => {
    const name = `@alvin0/ai-agent-sdk-${slug}`
    const tarball = `artifacts/${slug}.tgz`
    writeFileSync(join(cwd, 'package/package.json'), JSON.stringify({ name, version }))
    const files = ['package/package.json', 'package/dist-web/wasm-bytes.js']
    const responses = slug === 'protocol-responses'
    if (slug === 'a2a') {
      const loader = 'package/dist-node/runtime.mjs'
      writeFileSync(join(cwd, loader), 'export {}\n')
      files.push(loader)
    }
    const edgeAsset = slug === 'a2a' ? fixture === 'a2a-worker' : !responses || fixture !== 'missing'
    if (edgeAsset) {
      const legacyName = slug === 'core' || (responses && fixture === 'legacy')
      const filename = legacyName ? 'sdk_bg.wasm' : `${slug}-sdk_bg.wasm`
      const module = `package/dist-edge/${filename}`
      writeFileSync(join(cwd, module), wasm)
      files.push(module)
    }
    execFileSync('tar', ['czf', tarball, ...files], { cwd })
    const digest = createHash('sha512').update(readFileSync(join(cwd, tarball))).digest()
    return { name, digest: digest.toString('hex'), integrity: 'sha512-' + digest.toString('base64') }
  })
}

function provenance(archive: Archive, commit: string) {
  const source = 'https://github.com/' + repository
  const ref = 'refs/heads/main'
  const predicateType = 'https://slsa.dev/provenance/v1'
  const statement = {
    predicateType,
    subject: [{ name: `pkg:npm/${archive.name.replace('@', '%40')}@${version}`, digest: { sha512: archive.digest } }],
    predicate: { buildDefinition: {
      externalParameters: { workflow: { ref, repository: source, path: '.github/workflows/release.yml' } },
      resolvedDependencies: [{ uri: 'git+' + source + '@' + ref, digest: { gitCommit: commit } }],
    } },
  }
  const payload = Buffer.from(JSON.stringify(statement)).toString('base64')
  return { attestations: [{ predicateType, bundle: { dsseEnvelope: { payload } } }] }
}

function registrySource(archives: readonly Archive[], commit: string, conflictingIntegrity?: string): string {
  const records = archives.flatMap((archive, index) => {
    const name = encodeURIComponent(archive.name)
    const integrity = index === 0 ? conflictingIntegrity ?? archive.integrity : archive.integrity
    return [
      [`/${name}/${version}`, { dist: { integrity } }],
      [`/-/npm/v1/attestations/${name}@${version}`, provenance(archive, commit)],
    ]
  })
  return `const records = new Map(${JSON.stringify(records)})
    globalThis.fetch = async url => Response.json(records.get(new URL(url).pathname))`
}

function runPlan(cwd: string, source: string) {
  const registry = join(cwd, 'registry.mjs')
  const output = join(cwd, 'job-output')
  writeFileSync(registry, source)
  writeFileSync(output, '')
  const result = spawnSync(process.execPath, ['--import', pathToFileURL(registry).href, script, 'artifacts'], {
    cwd, encoding: 'utf8', env: { ...process.env, GITHUB_REPOSITORY: repository, GITHUB_OUTPUT: output },
  })
  return { code: result.status, error: result.stderr, pending: result.stdout, output: readFileSync(output, 'utf8') }
}

it('checks bytes and npm source before recovering a fully published version with no tag', () => {
  const cwd = mkdtempSync(join(tmpdir(), 'npm-recovery-'))
  const git = (...args: string[]) => execFileSync('git', args, { cwd, encoding: 'utf8' }).trim()
  try {
    git('init', '-q')
    git('-c', 'user.name=test', '-c', 'user.email=test@example.invalid', '-c', 'commit.gpgSign=false',
      'commit', '-q', '--allow-empty', '-m', 'release')
    git('remote', 'add', 'origin', cwd)
    const head = git('rev-parse', 'HEAD')
    const archives = stageArchives(cwd)
    const run = (commit: string, integrity?: string) => runPlan(cwd, registrySource(archives, commit, integrity))
    expect(run(head, 'sha512-conflict')).toMatchObject({
      code: 1, error: expect.stringContaining('Conflicting published tarball: core.tgz'), output: '',
    })
    expect(run('b'.repeat(40))).toMatchObject({
      code: 1, error: expect.stringContaining('no matching release provenance'), output: '',
    })
    expect(run(head)).toMatchObject({ code: 0, pending: '', output: 'can_create_tag=true\n' })
    git('-c', 'tag.gpgSign=false', 'tag', 'v1.0.0')
    expect(run(head, 'sha512-changed')).toMatchObject({ code: 0, pending: '', output: 'can_create_tag=false\n' })
  } finally {
    rmSync(cwd, { recursive: true, force: true })
  }
}, 20_000)

it.each(['missing', 'legacy'] as const)('rejects a %s protocol WASM module before consulting npm', wasm => {
  const cwd = mkdtempSync(join(tmpdir(), 'npm-wasm-release-'))
  try {
    stageArchives(cwd, wasm)
    const result = runPlan(cwd, "globalThis.fetch = () => { throw Error('registry reached') }")
    const archive = '@alvin0/ai-agent-sdk-protocol-responses'
    const path = 'package/dist-edge/protocol-responses-sdk_bg.wasm'
    expect(result).toMatchObject({
      code: 1,
      error: expect.stringContaining(`Release archive ${archive} is missing ${path}`),
      output: '',
    })
    expect(result.error).not.toContain('registry reached')
  } finally {
    rmSync(cwd, { recursive: true, force: true })
  }
})

it('rejects an A2A archive with a Worker facade before consulting npm', () => {
  const cwd = mkdtempSync(join(tmpdir(), 'npm-a2a-release-'))
  try {
    stageArchives(cwd, 'a2a-worker')
    const result = runPlan(cwd, "globalThis.fetch = () => { throw Error('registry reached') }")
    expect(result).toMatchObject({
      code: 1,
      error: expect.stringContaining('Node-only release archive @alvin0/ai-agent-sdk-a2a contains a Worker facade'),
      output: '',
    })
    expect(result.error).not.toContain('registry reached')
  } finally {
    rmSync(cwd, { recursive: true, force: true })
  }
})
