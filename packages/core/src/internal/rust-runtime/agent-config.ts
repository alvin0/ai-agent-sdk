export interface AgentConfigBindings {
  validateTurnBoundFacts?(facts: Float64Array, overflow: string, exhausted: string): number
  validateCompactionConfig?(read: (fact: number, fallback: number) => number): number
}
