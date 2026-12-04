export interface ModelPolicyBindings {
  modelDefaultOutput(requested: number, outputCeiling: number, contextWindow: number): number
  modelTokenLimitExceeded(requested: number, limit: number, reserveInput: boolean): boolean
  modelInputPlan?(read: (fact: number) => number): number
  modelMetadataPlan?(read: (fact: number) => number): number
}
