import { defineTool } from '@alvin0/ai-agent-sdk-core'

export const model = { provider: 'fixture', id: 'scripted' }
export const instructions = 'Use the supplied tools for factual answers. Keep the final answer brief.'
export const question = 'Count broken rows owned by the North division across all four pages. Return only the count.'
const owners = Array.from({ length: 9 }, (_, id) => ({ id, division: id % 3 === 1 ? 'North' : 'South' }))
const rows = Array.from({ length: 208 }, (_, id) => ({ id, owner: id % 9, broken: id % 5 < 2 }))
export const expected = rows.filter(r => r.broken && owners[r.owner]?.division === 'North').length
const empty = { type: 'object', properties: {}, additionalProperties: false } as const
export const listRows = defineTool<{ page: number }>({
  name: 'list_rows', description: 'Read one page (1 to 4). Returns array of {id,owner,broken}.',
  parameters: { type: 'object', properties: { page: { type: 'integer' } }, required: ['page'] },
  execute({ page }) {
    if (!Number.isInteger(page) || page < 1 || page > 4) throw Error('page must be 1 through 4')
    return rows.slice((page - 1) * 52, page * 52)
  },
})
export const listOwners = defineTool({
  name: 'list_owners', description: 'Return array of {id,division}.', parameters: empty, execute: () => owners,
})
export function writer(onWrite: (changed: number) => void) {
  const localRows = rows.map(row => ({ ...row }))
  return defineTool({ name: 'fix_rows', description: 'Repair all broken rows in the fixture.',
    parameters: empty, execute() {
      const broken = localRows.filter(row => row.broken)
      for (const row of broken) row.broken = false
      onWrite(broken.length)
      return { fixed: broken.length }
    } })
}
export function analyst(sync = false) {
  const wait = sync ? '' : 'await '
  return `const owners = ${wait}tools.list_owners({});
const north = owners.filter(o => o.division === 'North').map(o => o.id);
let count = 0;
for (let page = 1; page <= 4; page++) {
  const rows = ${wait}tools.list_rows({page});
  count += rows.filter(r => r.broken && north.includes(r.owner)).length;
}
return count;`
}
