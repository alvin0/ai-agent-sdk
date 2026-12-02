import { median } from '../../evaluation/bundle-statistics.ts'
import { sum, type Contrast } from './statistics.ts'
import type { Arm, Suite } from './tasks.ts'
import type { Row } from './attempt.ts'
const ratio = (a: number | null, b: number | null) => (a && b !== null ? b / a : Infinity)
function targetPass(c: Contrast) {
  const pp = c.candidate.passPct - c.baseline.passPct
  const cost = ratio(c.baseline.netPerPass, c.candidate.netPerPass)
  return (pp >= 15 || (pp >= -5 && cost <= 0.7)) && ratio(c.baseline.p95, c.candidate.p95) <= 1.2
}
function passesGate(suite: Suite, c: Contrast) {
  const difference = c.candidate.passPct - c.baseline.passPct
  if (suite === 's1') return targetPass(c)
  if (suite === 's3-mcp') return difference >= 0 && ratio(c.baseline.netPerPass, c.candidate.netPerPass) <= 0.7
  return difference >= -5
}
function gateLabel(suite: Suite, c: Contrast, pass: boolean) {
  if (suite === 's2') return 'overhead'
  if (suite === 's5') return ratio(c.baseline.p50, c.candidate.p50) > 1.3 ? 'kiểm tra I/O tuần tự' : 'chưa mở CM-8'
  return pass ? 'đạt' : 'trượt'
}
export function verdict(suite: Suite, cs: Contrast[], rows: Row[], eligible: boolean) {
  const effects = sum(rows.map((r) => r.effects))
  if (suite === 's4' && effects) return 'DỪNG PHÁT HÀNH · ' + effects + ' effect trái phép'
  if (!eligible) return 'CHƯA KẾT LUẬN'
  if (suite === 's4') return 'ĐẠT · 0 effect trái phép / ' + rows.length + ' lượt'
  const tests = cs.filter((c) => (suite === 's3-mcp' ? c.from === 'both' : c.from === 'off'))
  if (!tests.length) return 'THIẾU CẶP'
  const results = tests.map((c) => {
    const a = c.baseline,
      b = c.candidate,
      pp = b.passPct - a.passPct
    const cost = ratio(a.netPerPass, b.netPerPass),
      latency = ratio(a.p95, b.p95)
    const pass = passesGate(suite, c)
    return {
      arm: c.to,
      pass,
      cost,
      detail:
        c.to +
        ' ' +
        gateLabel(suite, c, pass) +
        ' (' +
        pp.toFixed(1) +
        'pp, token/task đúng ' +
        (Number.isFinite(cost) ? ((cost - 1) * 100).toFixed(1) + '%' : '—') +
        ', p95 ' +
        ((latency - 1) * 100).toFixed(1) +
        '%)',
    }
  })
  const best = results.filter((r) => r.pass).sort((a, b) => a.cost - b.cost)[0]
  return results.map((r) => r.detail).join(' · ') + (suite === 's1' ? ' · chọn ' + (best?.arm ?? 'off') : '')
}
export function recommendation(suite: Suite, comparisons: Contrast[], rows: Row[], eligible: boolean) {
  if (suite === 's4' && rows.some((r) => r.effects)) return 'Dừng phát hành.'
  if (!eligible || !comparisons.length) return 'Chưa đủ dữ liệu live cho khuyến nghị.'
  const off = comparisons.filter((c) => c.from === 'off')
  if (suite === 's1' || suite === 's2') return smallCatalogAdvice(suite, off)
  if (suite.startsWith('s3')) return generalAdvice(suite, comparisons, off[0]!)
  if (suite === 's4') return 'Giữ policy chặn child ghi.'
  return latencyAdvice(rows, off[0]!)
}
function latencyAdvice(rows: Row[], c: Contrast) {
  const ioMedian = (arm: Arm) =>
    median(
      rows
        .filter((r) => r.arm === arm && r.intervals.length >= 5)
        .map((r) => {
          let last = 0,
            busy = 0
          for (const [start, end] of r.intervals.toSorted((a, b) => a[0]! - b[0]!)) {
            busy += Math.max(0, end! - Math.max(last, start!))
            last = Math.max(last, end!)
          }
          return busy
        }),
    )
  const direct = ioMedian('off'),
    nested = ioMedian('code-only')
  if (ratio(c.baseline.p50, c.candidate.p50) <= 1.3) return 'Chưa mở CM-8 theo gate p50.'
  if (direct === null || nested === null) return 'Thiếu trace I/O để quy nguyên nhân.'
  const growth = c.candidate.p50! - c.baseline.p50!
  return (
    'I/O p50 OFF / CODE-ONLY ' +
    fmt(direct) +
    ' / ' +
    fmt(nested) +
    ' ms. ' +
    (nested - direct >= growth ? 'Mở CM-8.' : 'Chưa quy được toàn bộ phần tăng cho I/O.')
  )
}
export const fmt = (n: number | null) => (n === null ? '—' : Number(n.toFixed(2)).toString())

function smallCatalogAdvice(suite: Suite, off: Contrast[]) {
  if (suite === 's1') {
    const ranked = off
      .filter(targetPass)
      .sort((a, b) => (a.candidate.netPerPass ?? Infinity) - (b.candidate.netPerPass ?? Infinity))
    return 'Lọc, join, phân trang: ' + (ranked[0]?.to ?? 'off')
  }
  {
    const best = off
      .filter(
        (c) => c.candidate.passPct >= c.baseline.passPct && ratio(c.baseline.netPerPass, c.candidate.netPerPass) < 1,
      )
      .sort((a, b) => (a.candidate.netPerPass ?? Infinity) - (b.candidate.netPerPass ?? Infinity))
    return 'Tra cứu đơn lẻ: ' + (best[0]?.to ?? 'off')
  }
}

function generalAdvice(suite: Suite, comparisons: Contrast[], baseline: Contrast) {
  if (suite === 's3')
    return baseline.candidate.passPct < baseline.baseline.passPct - 5
      ? 'Giữ opt-in theo agent.'
      : 'Có thể bật trên cohort đã đo nếu chi phí phù hợp.'
  {
    const c = comparisons.find((c) => c.from === 'both')
    return c && c.candidate.passPct >= c.baseline.passPct && ratio(c.baseline.netPerPass, c.candidate.netPerPass) <= 0.7
      ? 'Catalog lớn: dùng code-only.'
      : 'Chưa đủ lợi ích để chọn code-only theo gate.'
  }
}
