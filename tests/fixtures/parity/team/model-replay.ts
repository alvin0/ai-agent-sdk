import { leanControlTools } from '../../../../packages/core/src/agent/team/managed-model-tools.ts'
import { ManagedModelSurface } from '../../../../packages/core/src/agent/team/managed-model-surface.ts'

export function modelReplay() {
  let seed = 147
  const profiles = Array.from({ length: 4 }, () => {
    seed = (Math.imul(1664525, seed) + 1013904223) >>> 0
    return { eager: (seed & 1) === 0, protected: (seed & 2) === 0 }
  })
  return profiles.map(profile => {
    const options = { progressiveToolDisclosure: !profile.eager, allowModelWorkerCancellation: !profile.protected }
    const managed = leanControlTools({ options, roleSchema: () => ({}) } as Parameters<typeof leanControlTools>[0])
    const surface = new ManagedModelSurface({
      options, team: { toolsFor: () => [{ name: 'get_agent_result' }] },
    } as unknown as ConstructorParameters<typeof ManagedModelSurface>[0])
    const tools = [...managed, ...surface.port.toolsFor('lead', 'full')].slice(0, 4)
      .map(({ name, description, parameters }) => ({ name, description, parameters }))
    return { ...profile, tools }
  })
}
