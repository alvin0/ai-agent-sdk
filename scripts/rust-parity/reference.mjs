// All ManagedAgentTeamOptions keys in @alvin0/ai-agent-sdk-core@0.1.19,
// dist/agent/team/managed-types.d.ts. Only this owner has been inventoried for added fixtures.
const teamOptions = new Set([
  'lifecycleHooks', 'registry', 'lead', 'leadName', 'leadDescription', 'team', 'maxWorkers',
  'progressUpdates', 'maxQueued', 'modelToolSurface', 'progressiveToolDisclosure', 'maxPendingInputs',
  'collaboration', 'delegationMode', 'depth', 'maxDepth', 'inheritLeadTools', 'leadOnlyTools',
  'autoLeadCoordination', 'workerTeamTools', 'requireWorkerText', 'maxTaskBytes', 'maxSpecialtyBytes',
  'defaultSpawnContext', 'roles', 'writeScopePolicy', 'maxDependencyReportBytes', 'maxRetainedWorkers',
  'workerTimeoutMs', 'observerTimeoutMs', 'closeTimeoutMs', 'allowModelWorkerCancellation', 'spawnTimeoutMs',
  'workerTemplate', 'workerFactory', 'leadSessionOptions', 'workerSessionOptions', 'workerSessionOptionsFactory',
  'onWorkerEvent',
])

export function checkAdded(row, fixtures, owns) {
  const added = fixtures.filter(name => name.startsWith('added-'))
  if (!added.length && row.added === undefined) return
  if (!added.length || !Array.isArray(row.added) || !row.added.length) {
    throw new Error('An added fixture and its added public options must be listed together')
  }
  for (const field of row.added) {
    if (typeof field !== 'string' || teamOptions.has(field)) {
      throw new Error(`Expected an option absent in 0.1.19, got ${field}`)
    }
    for (const name of added) {
      if (!owns(name, field)) throw new Error(`${name} has no matching public option ${field}`)
    }
  }
}

export function checkAddedEvidence(rows, glue, fixtures, surface) {
  const owners = new Map()
  for (const row of rows) {
    checkAdded(row, row.fixtures ?? [], (name, field) => {
      if (!surface(row).includes('core/agent:ManagedAgentTeamOptions.' + field)) return false
      owners.set(name, row.added)
      return true
    })
  }
  for (const name of fixtures) {
    if (name.startsWith('added-') && !owners.has(name)) throw new Error(`${name} needs a public option`)
  }
  for (const entry of glue) {
    checkAdded(entry, entry.evidence?.fixtures ?? [], (name, field) => owners.get(name)?.includes(field))
  }
  return owners
}
