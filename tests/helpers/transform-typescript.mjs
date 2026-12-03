import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import { fileURLToPath } from 'node:url'
import { transformSync } from 'rolldown/utils'

const sources = new URL('../../packages/', import.meta.url).href
const tests = new URL('../', import.meta.url).href

registerHooks({
  load(url, context, nextLoad) {
    if (!url.endsWith('.ts') || (!url.startsWith(sources) && !url.startsWith(tests))
      || url.includes('/node_modules/')) {
      return nextLoad(url, context)
    }
    const filename = fileURLToPath(url)
    const { code, errors } = transformSync(filename, readFileSync(filename, 'utf8'))
    if (errors.length > 0) throw new SyntaxError(errors.map(error => error.message).join('\n'))
    return { format: 'module', shortCircuit: true, source: code }
  },
})
