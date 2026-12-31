// Compare each prior business module, even if its inventory row was split.
import { execFileSync, spawnSync } from 'node:child_process'
import { existsSync, realpathSync } from 'node:fs'
import { resolve, sep } from 'node:path'
import { sharedItem } from './core-items.mjs'
import { checkAdded } from './reference.mjs'

const root = resolve('rust/core/src')

function coreItem(item) {
  if (typeof item !== 'string') return false
  const match = /^([a-z0-9_]+(?:\/[a-z0-9_]+)*\.rs)#([a-zA-Z_][a-zA-Z0-9_]*)$/.exec(item)
  if (!match || match[1].split('/').includes('js_glue')) return false
  const file = resolve(root, match[1])
  if (!existsSync(file) || realpathSync(file) !== file || !file.startsWith(root + sep)) return false
  return sharedItem(root, file, match[2])
}

function need(ok, module, reason) {
  if (!ok) throw new Error(`${module}: ${reason}`)
}

const nonempty = list => Array.isArray(list) && list.length > 0

function source(module) {
  const [crate, ...parts] = module.split('/')
  const path = parts.join('/')
  return `rust/${crate}/src/` + (path === 'js_glue.rs' ? path : 'js_glue/' + path)
}

function priorChange(sha, module) {
  if (typeof sha !== 'string' || !/^(?!0+$)[a-f0-9]{40}$/.test(sha)) return false
  const git = (...args) => execFileSync('git', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })
  try {
    // GitHub checks out only the two tips. Fetch just the evidence commit and its parent when necessary.
    if (process.env.GITHUB_ACTIONS === 'true' && git('rev-parse', '--is-shallow-repository').trim() === 'true'
        && spawnSync('git', ['cat-file', '-e', sha + '^'], { stdio: 'ignore' }).status !== 0) {
      git('fetch', '--no-tags', '--depth=2', '--no-write-fetch-head', 'origin', sha)
    }
    const diff = git('show', '--format=', '--no-renames', '--numstat', sha, '--', source(module))
    const [added, removed] = diff.split('\t')
    return Number(added) + Number(removed) > 0
  } catch {
    return false
  }
}

function checkEvidence(proof, module, fixtures, added) {
  const evidence = proof?.evidence
  need(evidence && proof.audited, module, 'audited migration evidence required')
  need(typeof evidence.removed === 'string' && evidence.removed.trim(), module, 'describe the decision removed')
  need(nonempty(evidence.items) && evidence.items.every(coreItem), module, 'unknown or missing core item')
  need(nonempty(evidence.fixtures) && evidence.fixtures.every(name => fixtures.has(name)), module,
    'missing comparison spec')
  checkAdded(proof, evidence.fixtures, (name, field) => added.get(name)?.includes(field))
  return evidence
}

export function checkDestinations(glue) {
  for (const row of glue) {
    if (row.kind === 'business') continue
    for (const item of row.evidence?.items ?? []) {
      need(coreItem(item), row.modules[0], 'unknown or JS-only core item ' + item)
    }
  }
}

export function checkMigrations(previous, glue, { changed, fixtures, added = new Map(), prior = priorChange }) {
  checkDestinations(glue)
  const byModule = new Map(glue.flatMap(row => row.modules.map(module => [module, row])))
  for (const module of previous.filter(row => row.kind === 'business').flatMap(row => row.modules)) {
    const row = byModule.get(module)
    if (row?.kind === 'business') continue
    const proof = row ?? glue.find(group => group.evidence?.deleted?.includes(module))
    const evidence = checkEvidence(proof, module, fixtures, added)
    if (!changed(module)) {
      need(prior(evidence.unchanged, module), module,
        'evidence.unchanged must name the migration commit')
    }
  }
}

export function changedGlue(ref) {
  const args = ['diff', '--no-renames', '--numstat', ref, '--', 'rust/*/src/js_glue*']
  const changes = execFileSync('git', args, { encoding: 'utf8' })
  const files = new Set(changes.split('\n').flatMap(line => {
    const [add, remove, path] = line.split('\t')
    return Number(add) + Number(remove) > 0 ? [path] : []
  }))
  return module => files.has(source(module))
}
