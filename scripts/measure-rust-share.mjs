import { readdirSync, readFileSync } from 'node:fs'
import { basename, dirname, extname, join, relative } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { parseArgs } from 'node:util'

const JS_EXTENSION = /\.(?:[cm]?ts|tsx|[cm]?js)$/
const GENERATED_TYPE_SECTION = /^\/\/ BEGIN @generated public types\n[\s\S]*?^\/\/ END @generated public types(?:\n|$)/gm
const DECLARATION = /\.d\.[cm]?ts$/
const GENERATED_HEADER = /^(?:\s*(?:\/\/!?|\/\*+|\*)\s*)+(?:@generated\b|(?:automatically )?generated (?:by\b|file\b)|do not edit\b)/im

// Preserve offsets and line breaks while hiding comments and (for structural
// analysis) literal contents. A space inside a literal still belongs to code
// only if there is some non-whitespace source on that line.
function scan(source, rust) {
  const trivia = /[^\s]/g
  const clean = []
  const structure = []
  const templates = []
  let template = false
  let expressionStart = true
  let offset = 0
  const emit = (end, kind = 'code') => {
    const value = source.slice(offset, end)
    clean.push(kind === 'comment' ? value.replace(trivia, ' ') : value)
    structure.push(kind === 'code' ? value : value.replace(trivia, ' '))
    offset = end
  }
  const through = (delimiter, start) => {
    const end = source.indexOf(delimiter, start)
    return end === -1 ? source.length : end + delimiter.length
  }
  const quoted = (start, delimiter, stopAtNewline = false) => {
    for (let i = start; i < source.length; i++) {
      if (source.startsWith(delimiter, i)) return i + delimiter.length
      if (stopAtNewline && source[i] === '\n') return i
      if (source[i] === '\\') i++
    }
    return source.length
  }
  const rustRaw = /(?:r|br|cr)(#*)"/y
  const rustChar = /'(?:[^'\\\n]|\\(?:u\{[\da-fA-F_]+\}|x[\da-fA-F]{2}|[^\n]))'/uy
  const jsRegex = /\/(?:\\[^\n]|\[(?:\\[^\n]|[^\]\\\n])*\]|[^/\[\\\n])+\/[a-z]*/y
  const word = /[\w$]+/y

  while (offset < source.length) {
    const char = source[offset]
    if (template) {
      if (source.startsWith('${', offset)) {
        templates.push(0)
        template = false
        expressionStart = true
        emit(offset + 2)
      } else if (char === '`') {
        template = false
        expressionStart = false
        emit(offset + 1, 'literal')
      } else {
        emit(Math.min(source.length, offset + (char === '\\' ? 2 : 1)), 'literal')
      }
    } else if (source.startsWith('//', offset)) {
      const end = source.indexOf('\n', offset + 2)
      emit(end === -1 ? source.length : end, 'comment')
    } else if (source.startsWith('/*', offset)) {
      if (!rust) {
        emit(through('*/', offset + 2), 'comment')
        continue
      }
      let depth = 1
      let end = offset + 2
      while (end < source.length && depth > 0) {
        if (source.startsWith('/*', end)) { depth++; end += 2 }
        else if (source.startsWith('*/', end)) { depth--; end += 2 }
        else end++
      }
      emit(end, 'comment')
    } else {
      rustRaw.lastIndex = rustChar.lastIndex = jsRegex.lastIndex = word.lastIndex = offset
      const raw = rust ? rustRaw.exec(source) : null
      const character = rust && char === "'" ? rustChar.exec(source) : null
      const regex = !rust && char === '/' && expressionStart ? jsRegex.exec(source) : null
      if (raw || character || regex || char === '"' || (!rust && (char === "'" || char === '`'))) {
        expressionStart = false
        template = char === '`'
        const end = raw ? through('"' + raw[1], rustRaw.lastIndex)
          : character ? rustChar.lastIndex
          : regex ? jsRegex.lastIndex
          : template ? offset + 1 : quoted(offset + 1, char, !rust)
        emit(end, 'literal')
        continue
      }
      const identifier = word.exec(source)
      if (identifier) {
        expressionStart = /^(?:return|throw|case|yield|await|typeof|void|delete|in|of|instanceof)$/.test(identifier[0])
        emit(word.lastIndex)
        continue
      }
      const depth = templates.at(-1)
      if (depth !== undefined && char === '{') templates[templates.length - 1]++
      if (depth !== undefined && char === '}') {
        if (depth === 0) {
          templates.pop()
          template = true
        } else templates[templates.length - 1]--
      }
      if (!/\s/.test(char)) expressionStart = /[([{=,:;!?&|+*%~^<>/-]/.test(char)
      emit(offset + 1)
    }
  }
  return { clean: clean.join(''), structure: structure.join('') }
}

const empty = () => ({ raw: 0, code: 0 })
const sum = (left, right) => ({ raw: left.raw + right.raw, code: left.code + right.code })

function testModules(structure) {
  const spans = []
  const externalModules = []
  const declaration = /#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\](?:\s*#\s*\[[^\]]*\])*\s*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+(\w+)\s*([;{])/g
  for (const match of structure.matchAll(declaration)) {
    const start = match.index
    if (start < (spans.at(-1)?.[1] ?? 0)) continue
    let end = start + match[0].length
    if (match[2] === '{') {
      let depth = 1
      while (end < structure.length && depth > 0) {
        const token = structure[end++]
        if (token === '{') depth++
        if (token === '}') depth--
      }
    } else {
      externalModules.push(match[1])
    }
    spans.push([start, end])
  }
  return { spans, externalModules }
}

export function countLines(source, language, { testFile = false } = {}) {
  source = source.replace(/\r\n?/g, '\n')
  const { clean, structure } = scan(source, language === 'rust')
  const { spans, externalModules } = language === 'rust' && !testFile
    ? testModules(structure) : { spans: [], externalModules: [] }
  const sourceLines = empty()
  const testLines = empty()
  let offset = 0
  let spanIndex = 0
  for (const line of clean.split('\n')) {
    if (offset === clean.length) break // A terminal newline does not start a new physical line.
    const end = offset + line.length
    while (spans[spanIndex]?.[1] <= offset) spanIndex++
    let cursor = offset
    let sourceOnLine = false
    for (let i = spanIndex; spans[i]?.[0] <= end; i++) {
      const [start, stop] = spans[i]
      if (clean.slice(cursor, start).trim()) sourceOnLine = true
      cursor = stop
    }
    const inModule = cursor > offset && !sourceOnLine && !clean.slice(cursor, end).trim()
    const counts = testFile || inModule ? testLines : sourceLines
    counts.raw++
    if (line.trim()) counts.code++
    offset = end + 1
  }
  return { source: sourceLines, tests: testLines, externalModules }
}

function directories(path) {
  return readdirSync(path, { withFileTypes: true }).filter(entry => entry.isDirectory())
    .map(entry => entry.name).sort()
}

function files(path) {
  try {
    return readdirSync(path, { withFileTypes: true, recursive: true })
      .filter(entry => entry.isFile()).map(entry => join(entry.parentPath, entry.name)).sort()
  } catch (error) {
    if (error.code === 'ENOENT') return []
    throw error
  }
}

export function measure(root, { onHandwritten } = {}) {
  const excludedGenerated = []
  const excludedGeneratedSections = []
  const read = path => {
    const source = readFileSync(path, 'utf8')
    const name = relative(root, path).replaceAll('\\', '/')
    if (GENERATED_HEADER.test(source.split('\n', 12).join('\n'))) {
      excludedGenerated.push(name)
      return undefined
    }
    if (!JS_EXTENSION.test(path)) return source
    const normalized = source.replace(/\r\n?/g, '\n')
    const remaining = normalized.replace(GENERATED_TYPE_SECTION, '')
    if (remaining !== normalized) excludedGeneratedSections.push(name)
    return remaining
  }

  const crates = directories(join(root, 'rust')).flatMap(name => {
    const path = join(root, 'rust', name)
    const paths = files(join(path, 'src')).filter(file => file.endsWith('.rs'))
    const tests = files(join(path, 'tests')).filter(file => file.endsWith('.rs'))
    if (paths.length + tests.length === 0) return []
    const parsed = new Map()
    const testOnly = new Set()
    for (const file of paths) {
      const contents = read(file)
      if (contents === undefined) continue
      const counts = countLines(contents, 'rust')
      parsed.set(file, counts)
      const stem = basename(file, extname(file))
      const parent = ['lib', 'main', 'mod'].includes(stem) ? dirname(file) : join(dirname(file), stem)
      for (const module of counts.externalModules) {
        testOnly.add(join(parent, module + '.rs'))
        testOnly.add(join(parent, module, 'mod.rs'))
      }
    }
    let rust = empty(), rustTest = empty()
    for (const [file, counts] of parsed) {
      if (testOnly.has(file)) rustTest = sum(rustTest, counts.source)
      else rust = sum(rust, counts.source)
      rustTest = sum(rustTest, counts.tests)
    }
    for (const file of tests) {
      const contents = read(file)
      if (contents !== undefined) rustTest = sum(rustTest, countLines(contents, 'rust', { testFile: true }).tests)
    }
    return [{ name: `rust/${name}`, rust, rustTest }]
  })

  const packages = directories(join(root, 'packages')).map(name => {
    let ts = empty(), declarations = empty()
    for (const file of files(join(root, 'packages', name, 'src')).filter(file => JS_EXTENSION.test(file))) {
      const contents = read(file)
      if (contents === undefined) continue
      const { source } = countLines(contents, 'js')
      if (DECLARATION.test(file)) declarations = sum(declarations, source)
      else {
        ts = sum(ts, source)
        onHandwritten?.(relative(root, file).replaceAll('\\', '/'), source.code)
      }
    }
    return { name: `packages/${name}`, ts, declarations }
  })
  const total = (rows, key) => rows.reduce((counts, row) => sum(counts, row[key]), empty())
  const totals = {
    rust: total(crates, 'rust'), rustTest: total(crates, 'rustTest'),
    ts: total(packages, 'ts'), declarations: total(packages, 'declarations'),
  }
  const denominator = totals.rust.code + totals.ts.code
  return {
    packages, crates, totals, excludedGenerated, excludedGeneratedSections,
    rustSharePercent: denominator === 0 ? 0 : Number((100 * totals.rust.code / denominator).toFixed(2)),
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { values } = parseArgs({ options: { json: { type: 'boolean' } } })
  const result = measure(fileURLToPath(new URL('..', import.meta.url)))
  if (values.json) console.log(JSON.stringify(result, null, 2))
  else {
    const columns = (name, counts) => ({ [`${name} raw`]: counts.raw, [`${name} code`]: counts.code })
    console.table([...result.packages, { name: 'Total', ...result.totals }].map(({ name, ts, declarations }) => ({
      Package: name, ...columns('TS/JS', ts), ...columns('declarations', declarations),
    })))
    console.table([...result.crates, { name: 'Total', ...result.totals }].map(({ name, rust, rustTest }) => ({
      Crate: name, ...columns('Rust', rust), ...columns('rust-test', rustTest),
    })))
    console.log(`Excluded generated files: ${result.excludedGenerated.join(', ') || 'none'}`)
    console.log(`Excluded generated sections: ${result.excludedGeneratedSections.join(', ') || 'none'}`)
    console.log(`rust share = ${result.totals.rust.code} / (${result.totals.rust.code} + ${result.totals.ts.code}) = ${result.rustSharePercent.toFixed(2)}%`)
  }
}
