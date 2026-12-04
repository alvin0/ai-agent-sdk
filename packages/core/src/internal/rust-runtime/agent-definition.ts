export interface AgentDefinitionBindings {
  agentDefinitionError?(read: (field: number, operation: number) => number): number
  agentDefinitionTextValid?(units: Uint16Array, identifier: boolean): boolean
  agentDefinitionStringValid?(value: string, identifier: boolean): boolean
}
