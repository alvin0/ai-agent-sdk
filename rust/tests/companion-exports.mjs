export const companionExports = {
  a2a: ['A2AStream'],
  mcp: ['McpPolicy', 'mcpCatalogPlan'],
  sandbox: ['sandboxGrantPlan', 'sandboxNarrowAuthority', 'sandboxResourceBreach'],
}

export const nativeCompanionExports = new Set(Object.values(companionExports).flat())
