import { readFile, writeFile, readdir } from 'node:fs/promises'
import { hash } from './fixture.ts'

const dir=process.argv[2]
if(!/^artifacts\/spikes\/code-mode-b-[0-9TZ-]+$/.test(dir ?? '')) throw Error('Pass the Worker B artifact directory')
const read=name=>readFile(dir+'/'+name,'utf8')
const rows=(await read('runs.jsonl')).trim().split('\n').filter(Boolean).map(JSON.parse)
const summary=JSON.parse(await read('summary.json'))
const cases=JSON.parse(await read('scripted.json'))
const arms=['OFF','ON-JSON','ON-TYPED']
const development=rows.filter(r=>r.phase==='development')
const graded=development.filter(r=>r.status!=='infra-failed')
const programs=graded.flatMap(r=>r.programs.map(p=>({...p,arm:r.arm})))
const pilot=rows.filter(r=>r.phase==='pilot')
const count=xs=>xs.length
const sum=xs=>xs.reduce((a,b)=>a+b,0)
const pct=(a,b)=>b ? (100*a/b).toFixed(0)+'%' : '—'
const med=xs=>{if(!xs.length)return '—'; const a=xs.toSorted((x,y)=>x-y);return (a[Math.floor((a.length-1)/2)]+a[Math.floor(a.length/2)])/2}
const p95=xs=>xs.toSorted((a,b)=>a-b)[Math.ceil(xs.length*.95)-1]??'—'
function metrics(arm,which) {
  const selected=development.filter(r=>r.arm===arm && (which==='Tất cả'||(r.category==='CONTROL')===(which==='Control')))
  const runs=selected.filter(r=>r.status!=='infra-failed')
  const ok=runs.filter(r=>r.status==='pass').length
  const total=sum(selected.map(r=>r.totalTokens??0))
  return {n:runs.length,ok,pass:pct(ok,runs.length),cost:ok ? Math.round(total/ok):'—',median:med(runs.map(r=>r.totalTokens).filter(Number.isFinite)),round:med(runs.map(r=>r.modelRounds)),latency:med(runs.map(r=>r.wallMs)),p95:p95(runs.map(r=>r.wallMs)),adopt:pct(runs.filter(r=>r.codeToolCalls).length,runs.length),err:sum(runs.map(r=>r.programErrors.length)) }
}
const typed=metrics('ON-TYPED','Tất cả'), json=metrics('ON-JSON','Tất cả')
const lost=programs.filter(p=>p.normalize?.oraclePass && !p.strict?.oraclePass)
const finished=graded.length===36
const bullets=[]
if(finished) {
  const winsAll=typed.ok>json.ok && typed.cost<json.cost && typed.err<json.err
  bullets.push((winsAll?'Có, ON-TYPED hơn ở cả ba chỉ số':'Không, ON-TYPED không hơn ở cả ba chỉ số')+' (B1). ON-TYPED / ON-JSON đúng '+typed.ok+'/12 và '+json.ok+'/12, có '+typed.err+' và '+json.err+' lỗi program. Token/task đúng là '+typed.cost+' và '+json.cost+' ('+((typed.cost/json.cost-1)*100).toFixed(1)+'%).')

} else bullets.push('Không đủ dữ liệu cho B1. ON-TYPED có '+typed.n+'/12 lượt chấm được, ON-JSON có '+json.n+'/12.')
bullets.push(programs.length?
  (lost.length?'Có':'Không ghi nhận')+' chương trình đúng bị mất đáp án do hợp đồng strict (B2): '+lost.length+'/'+programs.length+'. Có '+programs.filter(p=>p.shape==='body-return').length+' thân hàm kết thúc bằng return, '+programs.filter(p=>p.shape==='async-arrow').length+' async arrow, '+programs.filter(p=>p.shape==='last-expression').length+' biểu thức cuối và '+programs.filter(p=>p.fenced).length+' đoạn có fence.':
  'Không đo được tần suất tự phát cho B2. Có 0 chương trình development. Trong kiểm thử scripted, strict thực hiện 1 lệnh get_row rồi trả null khi thiếu return.')

if(!finished) bullets.push('Không đủ dữ liệu cho B3. Chấm được '+graded.filter(r=>r.category!=='CONTROL').length+'/24 lượt target và '+graded.filter(r=>r.category==='CONTROL').length+'/12 lượt control.')
else {
  const t=arms.map(a=>metrics(a,'Target')), c=arms.map(a=>metrics(a,'Control'))
  bullets.push('B3. '+(t.slice(1).some(v=>v.ok>=t[0].ok && v.cost<t[0].cost)?'Có lợi trên target':'Không thấy lợi đồng thời về chất lượng và token trên target')+'. Token/task đúng theo thứ tự OFF, ON-JSON, ON-TYPED là '+t.map(v=>v.cost).join(' / ')+' trên target và '+c.map(v=>v.cost).join(' / ')+' trên control.')
}
const lines=['## Kết luận','',...bullets.map(s=>'- '+s),'','## Số liệu','',
'Kết quả development. Pilot và các lần thử lại do lỗi hạ tầng được ghi riêng. Dấu — là chưa đo được hoặc không có mẫu số.','','| Nhóm | Arm | Đúng/lượt | Tỷ lệ đúng | Token median | Token/task đúng | Round median | Wall p50/p95 (ms) | Dùng code | Lỗi program |','|---|---|---:|---:|---:|---:|---:|---:|---:|---:|']
for(const which of ['Target','Control','Tất cả']) for(const arm of arms) {
 const m=metrics(arm,which)
 lines.push('| '+[which,arm,m.ok+'/'+m.n,m.pass,m.median,m.cost,m.round,m.latency+' / '+m.p95,m.adopt,m.err].join(' | ')+' |')
}
if (finished) {
  lines.push('','So sánh ghép cặp trên cùng task và repeat. Trong bảng dưới, số âm ở cột token hoặc thời gian nghĩa là arm bên trái dùng ít hơn. Khoảng 95% là phân vị bootstrap trên các cặp (5.000 lần lấy mẫu lại, seed 20261202). Với 4–8 cặp mỗi nhóm, các khoảng chỉ có tính mô tả.','',
    '| Nhóm | So sánh | Số cặp | Δ tỷ lệ đúng (điểm %) | Δ token/task đúng (%) | Δ p95 wall (%) |','|---|---|---:|---:|---:|---:|')
  let state=20261202
  const random=()=>{ state=(Math.imul(1664525,state)+1013904223)>>>0; return state/2**32 }
  function changes(pairs) {
    const calc=r=>{const n=r.filter(v=>v.status==='pass').length;return [100*n/r.length,n?sum(r.map(v=>v.totalTokens))/n:NaN,p95(r.map(v=>v.wallMs))]}
    const a=calc(pairs.map(p=>p[0])), b=calc(pairs.map(p=>p[1]))
    return [a[0]-b[0],100*(a[1]/b[1]-1),100*(a[2]/b[2]-1)]
  }
  for(const group of ['Target','Control']) for(const [a,b] of [['ON-JSON','OFF'],['ON-TYPED','OFF'],['ON-TYPED','ON-JSON']]) {
    const selected=graded.filter(r=>(r.category==='CONTROL')===(group==='Control'))
    const pairs=selected.filter(r=>r.arm===a).map(r=>[r,selected.find(q=>q.task===r.task && q.repeat===r.repeat && q.arm===b)])
    const actual=changes(pairs)
    const boot=Array.from({length:5000},()=>changes(pairs.map(()=>pairs[Math.floor(random()*pairs.length)])))
    const fmt=(v,i)=>{const values=boot.map(d=>d[i]).filter(Number.isFinite).sort((a,b)=>a-b); return Number.isFinite(v) && values.length ? v.toFixed(1)+' ['+values[Math.floor(values.length*.025)].toFixed(1)+', '+values[Math.floor(values.length*.975)].toFixed(1)+']':'—' }
    lines.push('| '+[group,a+' − '+b,pairs.length,...actual.map(fmt)].join(' | ')+' |')
  }
}
lines.push('','Token/task đúng tính bằng tổng token được báo cho nhóm (kể cả lượt thất bại và thử lại) chia cho số lượt đúng. Wall đo từ lúc gọi session.run đến lúc nhận kết quả, trước khi chạy đối chứng scripted.','',
'Pilot có '+pilot.filter(r=>r.status!=='infra-failed').length+'/3 lượt chấm được. Lỗi hạ tầng (gồm thử lại) '+rows.filter(r=>r.status==='infra-failed').length+'. Tổng effect trái phép ghi nhận '+sum(rows.map(r=>r.unauthorizedEffects))+'.','',
'## Quan sát','',
'Trong '+cases.length+' ca scripted, cùng một lệnh đọc row-3 có amount = 94. ON-JSON chạy lệnh cuối thiếu return nhưng trả null, với mã lỗi trống. ON-TYPED trả đúng dữ liệu cho cả async arrow, biểu thức cuối trong fence và lời gọi callTool cũ.')
for(const arm of arms.slice(1)) {
 const ps=programs.filter(p=>p.arm===arm)
 const shapes=Object.entries(Object.groupBy(ps,p=>p.shape)).map(([k,v])=>k+' '+v.length)
 lines.push('',arm+' có '+ps.length+' chương trình development'+(ps.length?' ('+shapes.join(', ')+'), trong đó '+ps.filter(p=>p.fenced).length+' dùng fence.':'.'))
}
if(finished) {
  const sample=graded.find(r=>r.task==='JOIN-1' && r.arm==='ON-JSON' && r.repeat===1)
  if(sample?.programs[0]?.code.includes('Object.keys(b)')) lines.push('','Ở JOIN-1, repeat 1, ON-JSON thăm dò schema bằng đoạn `return [a,b.rows?.slice(0,2),Object.keys(b)]` rồi mới viết phép join. Ví dụ dưới ghi chương trình join cuối của cùng lượt.')
  const target=graded.filter(r=>r.category!=='CONTROL')
  const calls=arms.slice(1).map(a=>target.filter(r=>r.arm===a))
  const total=(rs,field)=>sum(rs.map(r=>r[field]))
  lines.push('','Trên tám lượt FILTER/JOIN mỗi arm, ON-JSON gọi execute_program '+total(calls[0],'codeToolCalls')+' lần và thực hiện '+total(calls[0],'childCalls')+' child call. ON-TYPED lần lượt là '+total(calls[1],'codeToolCalls')+' và '+total(calls[1],'childCalls')+'.')
}
const typedPrograms=programs.filter(p=>p.arm==='ON-TYPED')
if(typedPrograms.length) lines.push('','Trong ON-TYPED, '+typedPrograms.filter(p=>/\btools\s*[.[]/.test(p.code)).length+'/'+typedPrograms.length+' chương trình dùng namespace tools. Có '+typedPrograms.filter(p=>/\bcallTool(?:Result)?\s*\(/.test(p.code)).length+' chương trình gọi helper cũ.')
if(finished) {
  lines.push('','Chi phí từng task control, tính median trên hai repeat. CONTROL-1 là phép cộng 7 + 9. CONTROL-2 chỉ đọc row-3.','',
    '| Task | Arm | Median token | Median lượt gọi tool gốc | Dùng code |','|---|---|---:|---:|---:|')
  for(const task of ['CONTROL-1','CONTROL-2']) for(const arm of arms) {
    const rs=graded.filter(r=>r.arm===arm && r.task===task)
    lines.push('| '+[task,arm,med(rs.map(r=>r.totalTokens)),med(rs.map(r=>r.rootToolCalls)),pct(rs.filter(r=>r.codeToolCalls).length,rs.length)].join(' | ')+' |')
  }
}
lines.push('','### Ví dụ code model viết')
for(const arm of arms.slice(1)) {
 const row=graded.find(r=>r.arm===arm && r.task==='JOIN-1' && r.status==='pass' && r.programs.length) ?? rows.find(r=>r.arm===arm && r.programs.length)
 lines.push('',arm+(row?' ('+row.phase+', '+row.task+')':' chưa ghi nhận code từ model.'))
 if(row) lines.push('','~~~~js',row.programs.at(-1).code,'~~~~')
}
lines.push('','### Lỗi program trong pilot và development')
let errors=0
for(const r of rows) for(const p of r.programs.filter(p=>p.error)) {
 errors++; lines.push('',[r.phase,r.task,r.arm,'repeat '+r.repeat,p.error,p.message].join(' · '),'','~~~~js',p.code,'~~~~')
}
if(!errors) lines.push('','Không ghi nhận mã lỗi program trong các lượt live đã chạy.')
lines.push('','## Giới hạn','','Một model, sáu task đã công bố và hai repeat theo thiết kế. Seed xoay thứ tự arm giữa các task. Với cùng một task, thứ tự ba arm lặp lại ở repeat thứ hai, nên hiệu ứng thứ tự/cache vẫn có thể ảnh hưởng kết quả. Tổng token dùng số SDK báo, gồm cả token đọc từ cache. ON-TYPED đổi cả mô tả, namespace và chuẩn hoá, nên không thể quy riêng tác động cho khai báo TypeScript. So strict với normalize bằng replay độc lập trên fixture chỉ chấm được chương trình trả trực tiếp JSON đúng định dạng oracle. Chương trình trung gian hoặc dùng handle của lần gọi trước có thể không chấm được. Các ca scripted chỉ kiểm tra cơ chế.','','Trạng thái dừng: '+summary.stopReason,'','Dữ liệu gốc (cùng thư mục): [manifest.json](manifest.json), [runs.jsonl](runs.jsonl), [scripted.json](scripted.json), [summary.json](summary.json).')
await writeFile(dir+'/REPORT.md',lines.join('\n')+'\n')
const sums={}
for(const f of await readdir(dir)) if(f!=='SHA256SUMS.json') sums[f]=hash(await readFile(dir+'/'+f))
await writeFile(dir+'/SHA256SUMS.json',JSON.stringify(sums,null,2)+'\n')
console.log(bullets.join('\n'))
