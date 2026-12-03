import assert from 'node:assert/strict'
import {readFileSync,writeFileSync} from 'node:fs'
import {resolve,dirname,basename} from 'node:path'
const dir=resolve(process.argv[2])
assert.equal(dirname(dir),resolve('artifacts/spikes'))
assert.match(basename(dir),/^code-mode-d-[\dTZ-]+$/)
const rows=path=>readFileSync(path,'utf8').trim().split('\n').filter(Boolean).map(line=>JSON.parse(line))
const live=rows(dir+'/runs.jsonl')
const manifest=JSON.parse(readFileSync(dir+'/manifest.json','utf8'))
const {arms,tasks}=manifest
const older='artifacts/spikes/code-mode-b-2026-12-02T13-48-41-788Z'
const old=rows(older+'/runs.jsonl').filter(r=>r.phase==='development')
const data=live.filter(r=>r.phase==='development')
const valid=data.filter(r=>r.status!=='infra-failed')
const sum=(rs,key)=>rs.reduce((n,r)=>n+(r[key]??0),0)
const nfmt=x=>Number.isFinite(x)?Math.round(x).toString():'—'
const median=xs=>{xs=xs.toSorted((a,b)=>a-b);return (xs[Math.floor(xs.length/2)]+xs[Math.ceil(xs.length/2)-1])/2}
const p95=xs=>xs.toSorted((a,b)=>a-b)[Math.ceil(xs.length*.95)-1]
function metrics(rs){
  const complete=rs.filter(r=>r.status!=='infra-failed'),pass=rs.filter(r=>r.status==='pass').length
  const tokens=sum(rs,'totalTokens')/pass, uncached=(sum(rs,'uncachedInputTokens')+sum(rs,'outputTokens'))/pass
  return {n:complete.length,pass,calls:complete.filter(r=>r.codeToolCalls>0).length,tokens,uncached,
    cols:[pass+'/'+complete.length,nfmt(median(complete.map(r=>r.totalTokens))),nfmt(tokens),nfmt(uncached),median(complete.map(r=>r.modelRounds))||'—',nfmt(median(complete.map(r=>r.wallMs)))+' / '+nfmt(p95(complete.map(r=>r.wallMs))),complete.filter(r=>r.codeToolCalls>0).length+'/'+complete.length]}
}
const groups=[['Tất cả',()=>true],['Control',r=>r.category==='CONTROL'],['FILTER',r=>r.category==='FILTER'],['JOIN',r=>r.category==='JOIN'],['FILTER + JOIN',r=>r.category!=='CONTROL'],...tasks.map(t=>[t,r=>r.task===t])]
const stats=Object.fromEntries(groups.map(([name,f])=>[name,Object.fromEntries(arms.map(a=>[a,metrics(data.filter(r=>r.arm===a&&f(r)))]))]))
const triple=(group,key)=>arms.map(a=>nfmt(stats[group][a][key])).join(' / ')
const table=(header,body)=>['| '+header.join(' | ')+' |','|'+header.map(()=>'---').join('|')+'|',...body.map(row=>'| '+row.join(' | ')+' |')].join('\n')
const out=[]
const add=(s='')=>out.push(s)
add('## Kết luận')
const summary=JSON.parse(readFileSync(dir+'/summary.json','utf8'))
const full=valid.length===63
if(full) {
  const order=r=>[r.phase,r.task,r.arm,r.repeat]
  assert.deepEqual(live.filter(r=>r.status!=='infra-failed').map(order),manifest.schedule.map(order))
  for(const r of live.filter(r=>r.status!=='infra-failed')){
    for(const key of ['inputTokens','uncachedInputTokens','cachedInputTokens','cacheWriteTokens','outputTokens','totalTokens'])
      assert.equal(sum(r.rounds,key),r[key],r.task+' '+r.arm+' '+key)
    assert.equal(r.rounds.length,r.schemas.length)
    assert.equal(r.uncachedInputTokens+r.cachedInputTokens+r.cacheWriteTokens,r.inputTokens)
    assert.equal(r.inputTokens+r.outputTokens,r.totalTokens)
  }
  assert.equal(summary.liveTokens,sum(live,'totalTokens'))
  assert.ok(summary.liveTokens<=manifest.ceiling)
}
const adopted=stats['CONTROL-1']['CODE-ONLY']
if(full){
  const target=stats['FILTER + JOIN'],control=stats.Control
  const delta=(a,b)=>Math.round(100*(a/b-1))
  const cheaper=(a,b)=>Math.round(100*(1-a/b))
  add('- **D1q. Không.** Trên control, CODE-ONLY tốn hơn OFF '+delta(control['CODE-ONLY'].tokens,control.OFF.tokens)+'% nhưng ít hơn BOTH '+cheaper(control['CODE-ONLY'].tokens,control.BOTH.tokens)+'%. Trên FILTER/JOIN, CODE-ONLY vẫn tiết kiệm '+cheaper(target['CODE-ONLY'].tokens,target.OFF.tokens)+'% so với OFF và '+cheaper(target['CODE-ONLY'].tokens,target.BOTH.tokens)+'% so với BOTH. CODE-ONLY đúng '+stats['Tất cả']['CODE-ONLY'].pass+'/21, có '+valid.filter(r=>r.arm==='CODE-ONLY').flatMap(r=>r.programErrors).length+' lỗi program.')
  add('- D2q. '+(adopted.calls===3?'Có, model đã gọi code cả ba lần dù phép cộng không cần tool.':adopted.calls===0?'Không, model trả lời trực tiếp cả ba lần.':'Không bắt buộc. Model đôi khi vẫn gọi code cho phép cộng.')+' CONTROL-1 dùng code **'+adopted.calls+'/3** ở CODE-ONLY và '+stats['CONTROL-1'].BOTH.calls+'/3 ở BOTH.')
  const codeRows=valid.filter(r=>r.arm==='CODE-ONLY')
  const repeatsWithExtra=codeRows.filter(r=>r.codeToolCalls>1).length
  out[1]+=' Có '+repeatsWithExtra+' lượt phải gọi execute_program lần thứ hai.'
  const preferCode=control['CODE-ONLY'].uncached<=control.BOTH.uncached&&target['CODE-ONLY'].uncached<=target.BOTH.uncached&&stats['Tất cả']['CODE-ONLY'].pass>=stats['Tất cả'].BOTH.pass
  add("Đề xuất mặc định D3: '"+(preferCode?'code-only':'both')+"'. Với 4 tool, token chưa cache + output/task đúng của BOTH và CODE-ONLY lần lượt là "+nfmt(control.BOTH.uncached)+' và '+nfmt(control['CODE-ONLY'].uncached)+' trên control, '+nfmt(target.BOTH.uncached)+' và '+nfmt(target['CODE-ONLY'].uncached)+' trên FILTER/JOIN. Trên cả bảy task, CODE-ONLY giảm '+cheaper(stats['Tất cả']['CODE-ONLY'].uncached,stats['Tất cả'].BOTH.uncached)+'% so với BOTH theo chỉ số này.')
}else{
  add('- D1q. Không đủ dữ liệu live để kết luận về chi phí hoặc chất lượng. Đã chấm '+valid.length+'/63 lượt.')
  add('- D2q. Không đủ lượt để kết luận. CODE-ONLY dùng code '+adopted.calls+'/'+adopted.n+' lượt CONTROL-1 đã đo.')
  add("Đề xuất mặc định D3: 'both' (tạm giữ theo kế hoạch, "+valid.length+'/63 lượt đã chấm).')
}
add('## Số liệu')
add('Mỗi ô dùng các lượt development. Tổng token/task đúng tính cả token provider báo cho lượt sai và lượt retry rồi chia cho số lượt đúng. Cột chưa cache + output dùng hai bucket SDK tương ứng. P95 dùng nearest rank. Dùng code đếm lượt có ít nhất một lời gọi execute_program.')
add(table(['Nhóm','Arm','Đúng/lượt','Median token','Tổng/task đúng','Chưa cache + output/task đúng','Median vòng','Wall p50 / p95 ms','Dùng code'],groups.slice(0,4).flatMap(([g])=>arms.map(a=>[g,a,...stats[g][a].cols]))))
add(table(['Task','Tổng/task đúng OFF / BOTH / CODE-ONLY','Chưa cache + output/task đúng','Dùng code BOTH / CODE-ONLY'],tasks.map(t=>[t,triple(t,'tokens'),triple(t,'uncached'),[stats[t].BOTH,stats[t]['CODE-ONLY']].map(s=>s.calls+'/'+s.n).join(' / ')])))
add(table(['Arm','Số schema vòng 1 (live)','Tổng input vòng 1 (median)','Input cache đọc / cache ghi (toàn arm)'],arms.map(a=>{const rs=valid.filter(r=>r.arm===a);return [a,[...new Set(rs.map(r=>r.firstRoundSchemaCount))].join(', ')||'—',nfmt(median(rs.map(r=>r.firstRoundInputTokens))),sum(rs,'cachedInputTokens')+' / '+sum(rs,'cacheWriteTokens')]})))
add('Đối chiếu B trên sáu task chung, bỏ CONTROL-3 ở D. B có hai repeat và thêm schema update_row bị interceptor chặn. D có ba repeat và chỉ giữ bốn tool đọc.')
add(table(['Nhóm chung','Arm D / B','D đúng/lượt','D token/task đúng','B đúng/lượt','B token/task đúng'],[['FILTER/JOIN',r=>r.category!=='CONTROL'],['CONTROL-1/2',r=>r.category==='CONTROL'&&r.task!=='CONTROL-3']].flatMap(([g,f])=>['OFF','BOTH'].map(a=>{const b=a==='OFF'?'OFF':'ON-TYPED',d=metrics(data.filter(r=>r.arm===a&&f(r))),prev=metrics(old.filter(r=>r.arm===b&&f(r)));return [g,a+' / '+b,d.cols[0],nfmt(d.tokens),prev.cols[0],nfmt(prev.tokens)]}))))
add('## Quan sát')
const programs=valid.flatMap(r=>r.programs)
add('Các dạng code trong development: '+(Object.entries(Object.groupBy(programs,p=>p.shape)).map(([shape,ps])=>shape+' × '+ps.length).join(', ')||'chưa có mẫu')+'. Tổng effect trái phép '+sum(valid,'unauthorizedEffects')+'.')
for(const t of ['FILTER-1','JOIN-1','CONTROL-1','CONTROL-3']){
  const row=valid.find(r=>r.task===t&&r.arm==='CODE-ONLY'&&r.programs.length)
  if(row)add(row.task+', CODE-ONLY, repeat '+row.repeat+'\n\n```js\n'+row.programs[0].code.slice(0,500)+'\n```')
}
const failures=live.filter(r=>r.status!=='pass')
add('Các lượt sai hoặc lỗi hạ tầng: '+(failures.map(r=>r.phase+' '+r.task+' '+r.arm+' '+r.failureReason).join(' · ')||'0')+'. Các mã lỗi program: '+(live.flatMap(r=>r.programErrors).join(', ')||'0')+'.')
const arithmetic=valid.filter(r=>r.task==='CONTROL-1')
add('Với phép cộng, số lượt có gọi code theo OFF / BOTH / CODE-ONLY là '+arms.map(a=>arithmetic.filter(r=>r.arm===a&&r.codeToolCalls).length+'/'+arithmetic.filter(r=>r.arm===a).length).join(' / ')+'. Số child call tương ứng là '+arms.map(a=>sum(arithmetic.filter(r=>r.arm===a),'childCalls')).join(' / ')+'. Cả ba arm nhận cùng câu hỏi và instructions của B. Tỷ lệ này mô tả lựa chọn của model.')
add('Đối chứng scripted qua SDK đạt 3/3. CODE-ONLY chỉ hiện execute_program. Cùng lệnh get_row bị chặn khi gọi trực tiếp và thực thi đúng một lần khi gọi qua guest. Các counter của model scripted chỉ dùng để kiểm tra recorder.')
add('## Giới hạn')
add('Một model gpt-6.2-astra, effort medium, bảy task tổng hợp và tối đa ba repeat mỗi task/arm. Các arm dùng cùng prompt, xoay arm và task qua repeat. Cache provider và độ trễ mạng vẫn biến động. Ở catalog 48 tool, spike C đo CODE-ONLY giảm 81% tổng token/task đúng so với BOTH (cùng đúng 16/16). Hai fixture khác nhau chưa xác định được ngưỡng N. [Báo cáo C](../code-mode-c-2026-12-02T13-48-55-572Z/REPORT.md). Token chưa cache + output là chỉ số gần chi phí, không phải giá tiền.')
add('Pilot đúng '+live.filter(r=>r.phase==='pilot'&&r.status==='pass').length+'/3. Development có '+valid.length+'/63 lượt chấm được. Token live gồm pilot và retry: '+summary.liveTokens+'/800000. Trạng thái: '+summary.stopReason+'.')
add('Dữ liệu gốc: [runs.jsonl](runs.jsonl), [manifest và thứ tự chạy](manifest.json), [visibility.json](visibility.json), [scripted.json](scripted.json), [summary.json](summary.json).')
writeFileSync(dir+'/REPORT.md',out.join('\n\n')+'\n')
