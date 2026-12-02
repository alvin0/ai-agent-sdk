import { CONTEXT_SECTION_PRODUCER_PREFIX, captureContextSections } from '../../context/section.ts'
import type { ContextSection } from '../../context/types.ts'
import { programSectionId, type ProgramGrant } from '../../tool/nested.ts'
import { grantSizeError, resolveGrant } from '../../tool/program-grant.ts'
import type { ToolCatalog } from '../../tool/registry.ts'
import { describe } from '../program-support.ts'
import type { RunTurnOptions } from './types.ts'

function programSection(name: string, grant: ProgramGrant, programs: ReadonlySet<string>,
  catalog: ToolCatalog | undefined): ContextSection {
  return {
    id: programSectionId(name),
    resolve() {
      const render = catalog?.get(name)?.experimentalProgramContext
      if (!render) return undefined
      const tools = resolveGrant(grant, catalog, programs)
      const failure = grantSizeError(tools.size)
      const text = failure ? failure.code + ': ' + failure.message
        : render(Object.freeze([...tools.values()].flatMap(tool => tool ? [describe(tool)] : [])))
      return text === undefined ? undefined : { revision: text, text }
    },
  }
}

export function turnProgramSections(options: RunTurnOptions, grants?: ReadonlyMap<string, ProgramGrant>) {
  const names = new Set(grants?.keys())
  const current = Array.from(grants ?? [], ([name, grant]) => programSection(name, grant, names, options.tools))
  const authored = options.contextSections ?? []
  const known = new Set([...current, ...authored].map(section => section.id))
  const prefix = CONTEXT_SECTION_PRODUCER_PREFIX + 'program-'
  for (const { message: { source } } of options.history.surface()) {
    if (source.kind !== 'app' || !source.producer.startsWith(prefix)) continue
    const id = source.producer.slice(CONTEXT_SECTION_PRODUCER_PREFIX.length)
    if (!/^program-[a-f0-9]+(?:-[a-f0-9]+)*$/u.test(id) || known.has(id)) continue
    known.add(id)
    current.push({ id, resolve: () => undefined })
  }
  if (!current.length) return options.contextSections
  return captureContextSections([...authored, ...current])
}
