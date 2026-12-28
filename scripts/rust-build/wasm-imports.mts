import { readFileSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'

// wasm-bindgen 0.2.130 emits a fresh inner function and f.apply(this, arguments)
// for every throwing import. Keep its exact exception transfer and function
// body in one fixed-arity import. Unknown code shapes pass through unchanged.
const handler = new RegExp(
  '^function handleError\\(f, args\\) \\{\\n' +
  '    try \\{\\n' +
  '        return f\\.apply\\(this, args\\);\\n' +
  '    \\} (catch \\(e\\) \\{\\n' +
  '        const idx = addToExternrefTable0\\(e\\);\\n' +
  '        wasm\\.__wbindgen_exn_store\\(idx\\);\\n' +
  '    \\})\\n' +
  '\\}$',
  'm',
)
const wrapper = new RegExp(
  '^(        __wbg_\\w+: )function\\(\\) \\{ return ' +
  'handleError\\(function \\((arg\\d+(?:, arg\\d+)*)\\) \\{\\n' +
  '((?:            [^\\n]*\\n)+)        \\}, arguments\\); \\},$',
  'gm',
)

export function specializeImports(source: string): string {
  const transfer = handler.exec(source)?.[1]
  if (!transfer) return source
  const caught = transfer.replaceAll('\n', '\n        ')
  return source.replace(wrapper, (match: string, name: string, parameters: string, body: string) => {
    if (/\b(?:this|arguments|function|eval)\b/.test(body)) return match
    const statements = body.replace(/^ +/gm, '    $&')
    return name + 'function(' + parameters + ') {\n            try {\n' +
      statements + '            } ' + caught + '\n        },'
  })
}

export function specializeCoreImports(path: string): void {
  const input = readFileSync(path, 'utf8')
  const output = specializeImports(input)
  if (output !== input) writeFileSync(path, output)
}

// Bindgen emits this private ES module beside sdk.js. Runtime packages ship
// only sdk.js and the binary, so link the static declarations at build time.
export function inlineRecordHelpers(stage: string): void {
  const file = resolve(stage, 'sdk.js')
  const source = readFileSync(file, 'utf8')
  if (!source.includes('./snippets/')) return
  const recordImport = new RegExp(
    '^import \\{ ([\\w, ]+) \\} ' +
    "from '(\\./snippets/ai-agent-sdk-wasm-[\\da-f]+/src/js_glue/literals\\.js)';$",
    'm',
  )
  const match = recordImport.exec(source)
  if (!match?.[1] || !match[2]) throw new Error('Unexpected wasm-bindgen snippet import')
  const helper = readFileSync(resolve(stage, match[2]), 'utf8')
  for (const name of match[1].split(', ')) {
    if (!helper.includes(`export function ${name}(`)) throw new Error(`Unknown record helper ${name}`)
  }
  // Bindgen passes a helper that needs no argument glue straight to the binary,
  // through a namespace import. The binary keeps the module name as the key.
  const names = [...helper.matchAll(/^export function (\w+)\(/gm)].map(([, name]) => name)
  const linked = source
    .replace(recordImport, () => helper.replace(/^export function /gm, 'function '))
    .replace(/^import \* as (import\d+) from "([^"]+)"$/m, (whole, space: string, path: string) =>
      path === match[2] ? `const ${space} = { ${names.join(', ')} }` : whole)
  if (/\bfrom ['"]\.\/snippets\//.test(linked)) throw new Error('Unlinked wasm-bindgen snippet')
  // Only the linked promise helper receives this bindgen class.
  const continuation = /^export class PromiseContinuation \{/m
  if (continuation.test(linked)) {
    const types = resolve(stage, 'sdk.d.ts')
    const declarations = readFileSync(types, 'utf8')
    // An explicit export list keeps ambient declarations private in a .d.ts
    // module. Otherwise TypeScript also exposes the unexported class as a value.
    const internal = declarations.replace(continuation, 'declare class PromiseContinuation {')
    writeFileSync(types, internal + '\nexport {};\n')
  }
  writeFileSync(file, linked.replace(continuation, 'class PromiseContinuation {'))
  rmSync(resolve(stage, 'snippets'), { recursive: true })
}
