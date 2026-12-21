export const companionExports = {
  a2a: ['A2ASse', 'A2AStream', 'a2aCall', 'a2aExecute', 'a2aExecutorJs', 'a2aLinkJs', 'callHost', 'RustTask'],
  mcp: ['McpPolicy', 'mcpCatalogPlan', 'mcpDispatch', 'mcpJsBridge', 'mcpTask', 'RustTask'],
  sandbox: ['sandboxCall', 'sandboxResources', 'sandboxJsBridge', 'sandboxModeRank', 'sandboxPolicyIndex'],
}

const coreExports = new Set(['callHost', 'RustTask', 'mcpDispatch', 'mcpTask'])
export const nativeCompanionExports = new Set(
  Object.values(companionExports).flat().filter(name => !coreExports.has(name)),
)
