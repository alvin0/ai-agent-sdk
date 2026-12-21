import { createHash } from 'node:crypto'
import additions from './public-api-intentional.json' with { type: 'json' }

// Expand only the reviewed historical baseline. Never filter candidate tokens.
// A newer baseline already containing the additions must still catch removals.
export function reviewedBaseline(pkg, file, source) {
  const entry = additions.find(row => row.package === pkg && row.file === file)
  if (!entry) return source
  const normalized = source.replaceAll('\r\n', '\n')
  if (createHash('sha256').update(normalized).digest('hex') !== entry.baselineSha256) return source
  return entry.insertions.reduce((text, { after, add }) => {
    if (!after || !add || text.split(after).length !== 2) throw new Error('Invalid API addition in ' + file)
    return text.replace(after, () => after + add)
  }, normalized)
}
