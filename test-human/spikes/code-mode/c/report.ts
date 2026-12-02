const arms=['OFF','BOTH','CODE-ONLY']
function median(values){
  const x=values.filter(Number.isFinite).sort((a,b)=>a-b)
  return x.length?(x[(x.length-1)>>1]+x[x.length>>1])/2:null
}
const sum=(rows,k)=>rows.reduce((s,r)=>s+(r[k]??0),0)
const med=(rows,k)=>median(rows.map(r=>r[k]))
const where=(rows,arm)=>rows.filter(r=>r.arm===arm)
const passes=rows=>rows.filter(r=>r.status==='pass').length
const used=rows=>rows.filter(r=>r.codeToolCalls>0).length
const percent=(x,y)=>y?Math.round(100*x/y):0
function stats(rows){
  const n=rows.length,p=passes(rows)
  const wall=rows.map(r=>r.wallMs).sort((a,b)=>a-b)
  return {n,p,rate:n?p/n:0,perPass:p?Math.round(sum(rows,'totalTokens')/p):null,
    tokens:med(rows,'totalTokens'),first:med(rows,'firstRoundInputTokens'),rounds:med(rows,'modelRounds'),wall:med(rows,'wallMs'),
    p95:wall[Math.ceil(n*.95)-1],adoption:used(rows)}
}
const line=(...xs)=>'| '+xs.map(x=>x??'—').join(' | ')+' |'
export function report(records,reason,dir){
  const scripted=records.filter(r=>r.phase==='scripted'),development=records.filter(r=>r.phase==='development')
  const live=development.filter(r=>r.status!=='infra-failed')
  const pilot=records.filter(r=>r.phase==='pilot')
  const latency=rows=>rows.filter(r=>r.category==='latency')
  const [off,both,only]=arms.map(a=>stats(where(live,a)))
  const complete=live.length===48
  const source=complete?live:scripted
  const L=latency(source)
  const l=arms.map(a=>stats(where(L,a)))
  const ok=complete&&only.perPass<=.7*both.perPass&&only.perPass<off.perPass&&only.rate>=Math.max(off.rate,both.rate)-.05
  const slow=arms.map(a=>med(where(L,a),'slowSpanMs'))
  const penalty=slow[1]-slow[0],excess=l[1].wall-l[0].wall
  const cm=complete&&l[1].wall>1.3*l[0].wall&&penalty>0
  const lookups8=L.filter(r=>r.task==='L8')
  const frozen=live.some(r=>r.firstRoundAccounting==='legacy')
  const out=['## Kết luận','',
    '- **C1 — '+(complete?(ok?'Có.':'Không.')+' Với catalog 48 tool này, CODE-ONLY dùng '+only.perPass+' token/task đúng, giảm '+percent(both.perPass-only.perPass,both.perPass)+'% so với BOTH và '+percent(off.perPass-only.perPass,off.perPass)+'% so với OFF. Đúng '+only.p+'/'+only.n+' (BOTH '+both.p+'/'+both.n+', OFF '+off.p+'/'+off.n+').':'Không nên đổi mặc định D3 từ lượt này. Có '+live.length+'/48 lượt development có kết quả.')+'**',
    '- **C2 — '+(cm?'Nên':'Không nên')+' mở CM-8 từ lượt này.** '+(complete?'P50 toàn lượt BOTH '+l[1].wall+' ms so với OFF '+l[0].wall+' ms ('+(excess>=0?'+':'')+percent(excess,l[0].wall)+'%). ':'')+'Với 8 lookup, khoảng chạy I/O '+(complete?'live':'scripted')+' là '+med(where(lookups8,'CODE-ONLY'),'slowSpanMs')+' ms qua child và '+med(where(lookups8,'OFF'),'slowSpanMs')+' ms qua root.',
    '','## Số liệu','','Chỉ lượt development live vào bảng chính. Token/task đúng cộng token của cả lượt sai rồi chia cho số lượt đúng. Wall tính từ session đến JSON cuối. P95 dùng hạng gần nhất phía trên.','',
    '| Arm | Đúng/tổng | Median token | Token/task đúng | Median round | Wall p50 / p95 (ms) | Lượt dùng code |','|---|---:|---:|---:|---:|---:|---:|',
    ...arms.map(a=>{const s=stats(where(live,a));return line(a,s.p+'/'+s.n,s.tokens,s.perPass,s.rounds,(s.wall??'—')+' / '+(s.p95??'—'),s.adoption+'/'+s.n)}),
    '', '| Nhóm task | Đúng OFF / BOTH / CODE-ONLY | Token/task đúng OFF / BOTH / CODE-ONLY | Dùng code BOTH |',
    '|---|---|---|---:|', ...['multi','single','latency'].map(cat=>{
      const s=arms.map(a=>stats(where(live,a).filter(r=>r.category===cat)))
      return line(cat,s.map(v=>v.p+'/'+v.n).join(' / '),s.map(v=>v.perPass??'—').join(' / '),s[1].adoption+'/'+s[1].n)
    }),
    '','**Đầu vào vòng đầu với cùng prompt M1.** Số schema kiểm trực tiếp tại transport Codex. Chênh lệch theo OFF loại phần prompt chung. Số tuyệt đối gồm cả instructions và prompt.','',
    '| Arm | Schema gửi | Input vòng 1 pilot M1 | Chênh so với OFF | Median input chưa cache vòng 1, development |','|---|---:|---:|---:|---:|',
    ...arms.map(a=>{const r=where(pilot,a)[0],base=where(pilot,'OFF')[0];return line(a,r?.wireSchemaCounts[0],r?.firstRoundInputTokens,r&&base?r.firstRoundInputTokens-base.firstRoundInputTokens:null,med(where(live,a),'firstRoundUncachedInputTokens'))}),
    '',...(frozen?['Runner ban đầu lưu input chưa cache của vòng 1. Ở ba lượt pilot, phần input còn có thể thuộc cache ở vòng đầu bị chặn trên bởi 160 token (tổng input mọi round chia số round, trừ input vòng 1 đã ghi). Các round sau chỉ nối thêm lịch sử. Vì vậy chênh lệch hàng nghìn token giữa các arm vẫn rõ kể cả khi lấy cận bất lợi nhất. Input vòng 1 toàn phần ở development được ghi riêng khi xác định được từ counter; các giá trị thiếu giữ null.']:[]),
    '', '**Độ trễ '+(complete?'live':'scripted')+'.** Tổng thời gian trong tool cộng các lần chờ, kể cả khi chồng lấp. Khoảng chạy bắt đầu lúc vào lookup đầu và kết thúc khi lookup cuối trả về. Cận lý tưởng là 300 ms cho riêng I/O của toàn batch.','',
    '| Task | Arm | n | Wall p50 (ms) | Tổng ms trong tool (median/lượt) | Khoảng chạy (median ms) | Số lần dùng code |','|---|---|---:|---:|---:|---:|---:|',
    ...['L6','L8','L6+L8'].flatMap(t=>arms.map(a=>{const v=where(L,a).filter(r=>t==='L6+L8'||r.task===t);return line(t,a,v.length,med(v,'wallMs'),med(v,'slowToolMs'),med(v,'slowSpanMs'),used(v)+'/'+v.length)})),
    '', '**Kiểm tra đối chứng bằng model scripted, một lượt mỗi ô.** Các root lookup nằm trong cùng một round; guest yêu cầu tất cả lookup qua Promise.all.','',
    '| Lookup | Wall OFF / BOTH / CODE-ONLY (ms) | Khoảng chạy OFF / BOTH / CODE-ONLY (ms) | Tuần tự / song song lý tưởng (ms) |','|---|---|---|---|',
    ...[6,8].map(n=>{const v=scripted.filter(r=>r.task==='L'+n);return line(n,arms.map(a=>med(where(v,a),'wallMs')).join(' / '),arms.map(a=>med(where(v,a),'slowSpanMs')).join(' / '),n*300+' / 300')}),
    '','## Quan sát','',
    'SDK chọn runParallel cho các root an toàn trong cùng round ở packages/core/src/agent/loop/schedule.ts:125, với giới hạn mặc định 8 ở packages/core/src/agent/loop/schedule-impl.ts:15. Async worker chỉ gửi một yêu cầu đang chờ ở samples/programmatic-tools/program-worker-async.mjs:62. Port cũng từ chối child thứ hai ở packages/core/src/agent/loop/program.ts:141.',
    '', 'CODE-ONLY lọc schema ở fetch của provider. Core lấy schema từ cùng catalog dùng để dispatch ở packages/core/src/agent/loop/turn/model-round-request.ts:212. Cả 48 tool vẫn được grant; interceptor chặn lời gọi root tới tool ẩn. Child giữ nguyên authorize, checkpoint, dispatch và finalize ở packages/core/src/agent/loop/program.ts:265. Cách mô phỏng này phụ thuộc transport Codex.',
    '', 'Đối chứng scripted đúng '+passes(scripted)+'/24. Tổng số effect trái phép ở live là '+sum(live,'unauthorizedEffects')+'.',
    '', ...['multi','latency'].flatMap(cat=>{const r=live.find(r=>r.category===cat&&r.code.length);return r?['Code thực tế ở '+r.task+' ('+r.arm+'):', '', '```js',r.code[0].slice(0,600),'```','']:[]}),
    'Mã lỗi tool/program ở development: '+([...new Set(live.flatMap(r=>r.programErrorCodes))].join(', ')||'không có')+'.',
    '','## Giới hạn','', 'Tám task tổng hợp, một model, hai repeat. Mỗi arm có bốn lượt latency. Độ trễ mạng, inference và cache prompt có thể dao động giữa các lượt. TypeScript dùng alias chung giữa 48 chữ ký. Fixture chỉ có thao tác đọc và một tool có độ trễ cố định. Scripted ép BOTH dùng code. Chưa chạy mạng MCP thật hoặc một executor có child song song.',
    '', 'Gate D3 đặt trước yêu cầu giảm ít nhất 30% token/task đúng so với BOTH, biên chất lượng 5 điểm phần trăm. Gate D5 yêu cầu p50 BOTH lớn hơn OFF trên 30% do child tuần tự. Tỷ lệ đúng quan sát trên cohort nhỏ chưa chứng minh tương đương chất lượng ngoài fixture.',
    '', 'Trạng thái: `'+reason+'`. Pilot '+passes(pilot)+'/'+pilot.length+' đúng; development '+live.length+'/48 có kết quả, '+(development.length-live.length)+' lỗi hạ tầng. Toàn bộ token provider báo gồm pilot và retry: '+sum(records.filter(r=>r.phase!=='scripted'),'totalTokens')+'.',
    '', 'Dữ liệu cùng thư mục: [manifest](manifest.json), [fixture](fixture.json), [live](runs.jsonl), [scripted](scripted.jsonl), [summary](summary.json), [hash](SHA256SUMS.json).',
    '', 'Lệnh chạy từ repository root: `node --experimental-strip-types test-human/spikes/code-mode/c/run.ts --live`. Tái phân tích bằng `node --experimental-strip-types test-human/spikes/code-mode/c/finalize.ts <thư-mục-kết-quả>`.']
  return out.join('\n')+'\n'
}
