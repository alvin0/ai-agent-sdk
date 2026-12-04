import { decisionSampleModel } from '../../scripts/decision-sample-model.mts'

const OPENAI_MODEL = /^(?:ft:)?(?:gpt|chatgpt|o\d+|codex|(?:text-)?(?:davinci|babbage|curie|ada))(?:[.:_\-]|$)/iu

/** Keep explicitly configured non-OpenAI gateway models available. */
export function liveGatewayModel(model: string): string {
  const bareModel = model.split('/').at(-1) ?? model
  if (model.toLowerCase().startsWith('openai/') || OPENAI_MODEL.test(bareModel)) decisionSampleModel(bareModel)
  return model
}

/** These fixtures need an actual model switch. Codex advertises both defaults. */
export function codexLiveSwitchModel(primary: string): string {
  const model = decisionSampleModel(process.env.CODEX_LIVE_SWITCH_MODEL ?? 'gpt-6-sol')
  if (model === primary) throw new Error('CODEX_LIVE_SWITCH_MODEL must differ from the primary Codex model')
  return model
}
