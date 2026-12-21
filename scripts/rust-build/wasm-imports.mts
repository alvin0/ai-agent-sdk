import { readFileSync, writeFileSync } from 'node:fs'

// wasm-bindgen 0.2.130 emits a fresh inner function and f.apply(this, arguments)
// for every throwing import. Keep its exact exception transfer and function
// body in one fixed-arity import. Unknown code shapes pass through unchanged.
const handler = /^function handleError\(f, args\) \{\n    try \{\n        return f\.apply\(this, args\);\n    \} (catch \(e\) \{\n        const idx = addToExternrefTable0\(e\);\n        wasm\.__wbindgen_exn_store\(idx\);\n    \})\n\}$/m
const wrapper = /^(        __wbg_\w+: )function\(\) \{ return handleError\(function \((arg\d+(?:, arg\d+)*)\) \{\n((?:            [^\n]*\n)+)        \}, arguments\); \},$/gm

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
