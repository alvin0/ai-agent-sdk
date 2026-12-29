import { createHash } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseSync } from 'rolldown/utils'

const WORKSPACE_ROOT = fileURLToPath(new URL('../../', import.meta.url))

/**
 * The packages this feature may not change, with the export subpaths each one
 * publishes. `./package.json` is excluded: it is not a code entry point.
 */
export const UNTOUCHED_PACKAGES: Readonly<Record<string, readonly string[]>> = Object.freeze({
  core: ['.', './agent', './memory', './provider', './skills', './tools', './observability'],
  'provider-http': ['.'],
  'protocol-responses': ['.'],
  'protocol-anthropic-messages': ['.'],
  'protocol-gemini-interactions': ['.'],
  // Requirement 1.5: the two providers that already ship an embedding adapter.
  // Copilot adds a third; it replaces neither, so both surfaces are frozen here.
  'provider-openai': ['.'],
  'provider-gemini': ['.'],
})

interface EntrySurface {
  readonly exports: readonly string[]
  readonly declarationSha256: string
}

type PackageSurface = Readonly<Record<string, Readonly<Record<string, EntrySurface>>>>

export interface SurfaceSnapshot {
  readonly schemaVersion: number
  readonly packages: PackageSurface
}

export interface PackageManifest {
  readonly name: string
  readonly dependencies?: Readonly<Record<string, string>>
  readonly optionalDependencies?: Readonly<Record<string, string>>
  readonly peerDependencies?: Readonly<Record<string, string>>
  readonly exports?: Readonly<Record<string, string | Readonly<Record<string, string>>>>
  readonly bin?: Readonly<Record<string, string>>
  readonly aiAgentSdk?: { readonly runtime?: string }
}

export function manifestOf(directory: string): PackageManifest {
  return JSON.parse(
    readFileSync(join(WORKSPACE_ROOT, 'packages', directory, 'package.json'), 'utf8'),
  ) as PackageManifest
}

/** The emitted declaration file backing one export subpath. */
export function declarationPath(directory: string, subpath: string): string {
  const entry = manifestOf(directory).exports?.[subpath]
  const types = typeof entry === 'object' ? entry.types : undefined
  if (types === undefined) throw new Error(`packages/${directory} publishes no types for ${subpath}`)
  return join(WORKSPACE_ROOT, 'packages', directory, types.replace(/^\.\//, ''))
}

/**
 * The names an entry point publishes, read off the emitted declarations.
 *
 * The bundler ends every declaration file with one `export { … }` clause, so the
 * last clause in the file IS the surface — including the type-only names, which a
 * runtime `import()` cannot see and which are most of what DD-1 and DD-3 were
 * about.
 */
function exportedNames(declarations: string): readonly string[] {
  const clause = [...declarations.matchAll(/export\s*\{([^}]*)\}/g)].at(-1)
  if (clause?.[1] === undefined) throw new Error('declaration file carries no export clause')
  return clause[1]
    .split(',')
    .map(entry => entry.trim())
    .filter(entry => entry.length > 0)
    .map(entry => entry.replace(/^type\s+/, ''))
    // `X as Y` publishes `Y`; the local name is private.
    .map(entry => (entry.split(/\s+as\s+/).at(-1) ?? entry).trim())
    .sort()
}

/**
 * The declaration text, comments and whitespace removed.
 *
 * Hashing this instead of the raw file keeps a reworded doc comment from reading
 * as a surface change, while a changed signature, a new field on a published type
 * or a dropped one all still move the hash.
 */
export function declarationDigest(declarations: string): string {
  const { program, errors } = parseSync('public.d.ts', declarations)
  if (errors.length) throw new Error(errors.map(error => error.message).join('\n'))
  const imports: string[] = []
  const statements: string[] = []
  // Bundling can move a private definition and reorder its imports. Keep all
  // bindings, aliases, type qualifiers and external package identities.
  for (const node of program.body) {
    if (node.type !== 'ImportDeclaration' || !node.specifiers.length) {
      statements.push(declarations.slice(node.start, node.end))
      continue
    }
    const from = node.source.value.startsWith('.') ? '<private>' : node.source.value
    for (const specifier of node.specifiers) {
      const text = declarations.slice(specifier.start, specifier.end)
      imports.push(JSON.stringify([node.importKind, specifier.type, text, from]))
    }
  }
  const withoutComments = [...imports.sort(), ...statements].join('\n')
    .replace(/\/\*[\s\S]*?\*\//g, ' ')
    .split('\n')
    .filter(line => !line.trim().startsWith('//'))
    .join('\n')
  return createHash('sha256').update(withoutComments.replace(/\s+/g, ' ').trim()).digest('hex')
}

export function currentSurface(): PackageSurface {
  const packages: Record<string, Record<string, EntrySurface>> = {}
  for (const [directory, subpaths] of Object.entries(UNTOUCHED_PACKAGES)) {
    const entries: Record<string, EntrySurface> = {}
    for (const subpath of subpaths) {
      const path = declarationPath(directory, subpath)
      if (!existsSync(path)) {
        throw new Error(
          `${path} is missing; run \`pnpm build\` before the surface snapshot check`,
        )
      }
      const declarations = readFileSync(path, 'utf8')
      // The core barrel re-exports this interface from a separate declaration.
      // Include the interface itself so changes to its members affect the digest.
      let surface = declarations
      if (directory === 'core' && subpath === '.') {
        const types = readFileSync(join(WORKSPACE_ROOT, 'packages', 'core', 'dist', 'composition', 'agent',
          'types.d.ts'), 'utf8')
        const session = /^interface RuntimeAgentSession \{[\s\S]*?^\}/m.exec(types)?.[0]
        if (session === undefined) throw new Error('Missing RuntimeAgentSession declaration')
        surface += '\n' + session
      }
      entries[subpath] = {
        exports: exportedNames(declarations),
        declarationSha256: declarationDigest(surface),
      }
    }
    packages[manifestOf(directory).name] = entries
  }
  return packages
}

