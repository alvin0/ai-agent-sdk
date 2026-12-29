import type { ProviderRequest } from '../base/http-types.ts'
import type { HttpProviderOptions } from './http-options.ts'

type Options = HttpProviderOptions<object>
type State = { dialect: object; options: Options }
type Binding = { states?: WeakMap<object, State>; marker: symbol; configuredPrototype: object }
type Codec = { id: string; dialect?: object; thinkTags?: boolean }
type Selector = (request: ProviderRequest, dialect: object) => Codec | undefined

/** Subclasses that override translate retain their own async iterator. */
export function configuredCodec(binding: Binding, adapter: object, request: ProviderRequest) {
  const { options, dialect } = binding.states!.get(adapter)!
  if (Reflect.get(adapter, 'translate') !== Reflect.get(binding.configuredPrototype, 'translate')) return
  const translate = options.protocol.translate
  if (typeof translate !== 'function') return
  const marker = Object.getOwnPropertyDescriptor(translate, binding.marker)?.value as Codec | Selector | undefined
  const codec = typeof marker === 'function' ? marker(request, dialect) : marker
  if (codec === undefined) return
  const selected = codec.dialect
  const input = request.options
  return { id: codec.id, dialect: selected ?? dialect, options: {
    outputFormat: input.outputFormat, tools: input.tools, thinkTags: codec.thinkTags,
  } }
}

export function configuredClassifier(binding: Binding, adapter: object): Options['errorCode'] {
  const { options } = binding.states!.get(adapter)!
  const classify = options.errorCode
  if (classify === undefined) return undefined
  return (status, detail) => Reflect.apply(classify, options, [status, detail])
}
