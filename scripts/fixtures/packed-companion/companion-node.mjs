import { probe } from './companion-config.mjs'

if (probe.slug === 'mcp' && process.argv[2] === 'unavailable') {
  const { createMcpHttpClient } = await import('@alvin0/ai-agent-sdk-mcp')
  try {
    createMcpHttpClient({ serverName: 'packed', url: 'https://mcp.example.test/api' })
    throw new Error('MCP loaded without its Rust runtime')
  } catch (error) {
    if (error?.message !== 'The @alvin0/ai-agent-sdk-mcp package requires its Rust runtime') throw error
  }
  console.log(JSON.stringify({ backend: 'unavailable', calls: 0 }))
} else if (probe.slug === 'a2a' && process.argv[2] === 'unavailable') {
  const { createA2AAgentLink } = await import('@alvin0/ai-agent-sdk-a2a/client')
  await createA2AAgentLink({ client: {}, agentId: 'missing-runtime' }).then(
    () => { throw new Error('A2A ran without its Rust runtime') },
    error => {
      if (error?.message !== '@alvin0/ai-agent-sdk-a2a requires a Rust runtime') throw error
    },
  )
  console.log(JSON.stringify({ backend: 'unavailable', calls: 0 }))
} else if (probe.slug === 'sandbox' && process.argv[2] === 'unavailable') {
  await import('./companion-fixture.mjs').then(
    () => { throw new Error('Sandbox loaded without its Rust runtime') },
    error => {
      if (error?.message !== '@alvin0/ai-agent-sdk-sandbox requires a native or WASM Rust runtime') throw error
    },
  )
  console.log(JSON.stringify({ backend: 'unavailable', calls: 0 }))
} else {
  const { runCompanionEvidence } = await import('./companion-evidence.mjs')
  console.log(JSON.stringify(await runCompanionEvidence(process.argv[2])))
}
