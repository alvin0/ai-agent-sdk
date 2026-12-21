#!/usr/bin/env bash
# Run with window.py after building the relevant carriers. Linux x86_64.
set -euo pipefail
: "${ARCH17_GRANTED:?run via window.py}"
d=target/a17
src=scripts/perf/arch17
mkdir -p "$d"
case "${1:?choose release or allocations}" in
release)
for b in typescript native wasm; do
  for size in 512 128; do
    node --expose-gc $src/stream.mjs $b sizes 20 $size >$d/$b.$size
  done
  node --expose-gc $src/stream.mjs $b base >$d/$b.base
done
for b in native wasm;do
 for v in deltas block;do node --expose-gc $src/stream.mjs $b base 20 512 - $v >$d/$b.$v;done
done
h=scripts/perf/arch17/history.mjs
lanes=(typescript native wasm)
for i in 0 1 2 3 4 5;do
 for j in 0 1 2;do
  b=${lanes[$(((i+j)%3))]}
  node --expose-gc $h $b timing >$d/$b.$i.timing
 done
done
for b in native wasm;do
 node --expose-gc $h $b hooks 10000 >$d/$b.hooks
done
for n in 2 42;do
 napi-count bash -c 'node --expose-gc scripts/perf/arch17/history.mjs native count "$1" >target/a17/history.ok' _ "$n" >$d/$n.napi
 grep setup $d/history.ok || test -s $d/history.ok
done
node --expose-gc --cpu-prof --cpu-prof-interval 80 --cpu-prof-dir=$d --cpu-prof-name=history.cpuprofile $h wasm profile 7 >$d/wasm.times
perf record -q -k mono -e cycles:u -F 499 -g --call-graph dwarf,8192 -o $d/h.data -- node --expose-gc $h native profile 7 >$d/native.times
;;
allocations)
s=scripts/perf/arch17/stream.mjs
for c in 512 128;do
node --expose-gc $s native alloc 20 $c >$d/native.$c.alloc 3>$d/$c.bin 2>$d/$c.charge
done
node --expose-gc $s wasm alloc 20 512 >$d/wasm.alloc
for b in typescript native wasm;do
  stage=parse1
  if [ "$b" = typescript ];then stage=encode-agent-end;fi
  for t in beforeBlock "$stage" agent-end;do node --expose-gc $s $b snap 20 512 "$t" >$d/$b.$t.snap;done
done
for b in typescript native wasm;do
 for c in 140 141;do node --expose-gc $s $b base 20 $c >$d/$b.$c;done
done
node --expose-gc $s typescript snap 20 512 encode-assistant-message >$d/ts.snap
;;
*) exit 2 ;;
esac
