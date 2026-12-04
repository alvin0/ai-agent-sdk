import type { GenerateOptions } from '../contract/generate-options.ts'
import type { ResolvedModelInfo } from '../contract/model-info.ts'
import { ModelError } from '../errors/model-error.ts'
import { getRustRuntime } from '../internal/rust-runtime/index.ts'
import {
  contentHasDocument, contentHasImage, projectDocumentsForTextModel, projectImagesForTextModel,
} from '../message/projection.ts'

const inputFacts = { image: 0, document: 1, imagePolicy: 2, documentPolicy: 3 } as const
const policies = { missing: 0, strict: 1, project: 2, invalid: 3 } as const
const inputPlans = {
  preserve: 0, projectImage: 1, projectDocument: 2, invalidImage: 4, invalidDocument: 5,
  requireImage: 6, requireDocument: 7,
} as const

function inputPolicy(value: unknown): number {
  switch (value) {
    case undefined: return policies.missing
    case 'strict': return policies.strict
    case 'project': return policies.project
    default: return policies.invalid
  }
}

function modelInputFacts(withConfig: GenerateOptions,
  effective: ResolvedModelInfo['inputModalities']): (fact: number) => number {
  return (fact) => {
    switch (fact) {
      case inputFacts.image: return unsupportedInput(withConfig, effective, 'image')
      case inputFacts.document: return unsupportedInput(withConfig, effective, 'document')
      case inputFacts.imagePolicy: return inputPolicy(withConfig.imagePolicy)
      case inputFacts.documentPolicy: return inputPolicy(withConfig.documentPolicy)
      default: throw new Error('Unknown model input fact')
    }
  }
}

function unsupportedInput(options: GenerateOptions, effective: ResolvedModelInfo['inputModalities'],
  modality: 'image' | 'document'): number {
  if (effective === undefined || effective.includes(modality)) return 0
  const hasContent = modality === 'image' ? contentHasImage : contentHasDocument
  return options.messages.some(message => hasContent(message.content)) ? 1 : 0
}

function validPolicy(fact: number, read: (fact: number) => number): boolean {
  return read(fact) === policies.missing || read(fact) === policies.strict || read(fact) === policies.project
}

function compatibilityInputPlan(read: (fact: number) => number): number {
  const image = read(inputFacts.image) !== 0
  const document = read(inputFacts.document) !== 0
  if (!validPolicy(inputFacts.imagePolicy, read)) return inputPlans.invalidImage
  if (!validPolicy(inputFacts.documentPolicy, read)) return inputPlans.invalidDocument
  if (image && read(inputFacts.imagePolicy) === policies.strict) return inputPlans.requireImage
  if (document && read(inputFacts.documentPolicy) === policies.strict) return inputPlans.requireDocument
  return (image ? inputPlans.projectImage : inputPlans.preserve)
    | (document ? inputPlans.projectDocument : inputPlans.preserve)
}

function checkInputPlan(plan: number, model: ResolvedModelInfo): void {
  switch (plan) {
    case inputPlans.invalidImage: throw new ModelError('invalid image policy', 'INVALID_IMAGE_POLICY')
    case inputPlans.invalidDocument: throw new ModelError('invalid document policy', 'INVALID_DOCUMENT_POLICY')
    case inputPlans.requireImage: throw new ModelError(
      `model ${model.id} does not support required image input`, 'UNSUPPORTED_IMAGE_INPUT',
    )
    case inputPlans.requireDocument: throw new ModelError(
      `model ${model.id} does not support required document input`, 'UNSUPPORTED_DOCUMENT_INPUT',
    )
  }
}

export function projectCallInput(withConfig: GenerateOptions, model: ResolvedModelInfo): GenerateOptions {
  const read = modelInputFacts(withConfig, withConfig.inputModalities ?? model.inputModalities)
  const plan = getRustRuntime()?.modelInputPlan?.(read) ?? compatibilityInputPlan(read)
  checkInputPlan(plan, model)
  const withImages = (plan & inputPlans.projectImage) !== 0
    ? { ...withConfig, messages: projectImagesForTextModel(withConfig.messages) }
    : withConfig
  return (plan & inputPlans.projectDocument) !== 0
    ? { ...withImages, messages: projectDocumentsForTextModel(withImages.messages) }
    : withImages
}
