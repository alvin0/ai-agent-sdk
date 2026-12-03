import { resolveSandboxPolicy, writableRoots } from '@alvin0/ai-agent-sdk-sandbox'

export function runCompanionFixture() {
  const policy = resolveSandboxPolicy({ cwd: '/repo' }, {
    mode: 'workspace-write', workspaceRoot: '/fallback',
    entries: [{ path: '/repo/build', access: 'write' }],
  })
  const grants = writableRoots(policy)
  if (policy.workspaceRoot !== '/repo' || [...grants.roots].join(',') !== '/repo'
    || !grants.denied.includes('/repo/.git')) throw new Error('Invalid public sandbox fixture evidence')
}
