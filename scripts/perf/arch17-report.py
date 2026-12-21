"""Aggregate Arch17 monotonic phase windows. Run from the directory of the captures."""
import bisect
import collections
import glob
import json
import re
import statistics
import sys
from pathlib import Path

Counter = collections.Counter


def read(name):
    return json.loads(Path(name).read_text())


class Windows:
    def __init__(self, name):
        report = read(name)
        self.pid = str(report['pid'])
        self.intervals = report['intervals']
        self.starts = [row[1] for row in self.intervals]
        self.count = Counter()
        for phase, start, stop, n in self.intervals:
            self.count[phase] += n
            assert stop >= start

    def lookup(self, us):
        i = bisect.bisect_right(self.starts, us) - 1
        if i >= 0 and us < self.intervals[i][2]:
            return self.intervals[i][0]


def timing(context=False):
    for lane in ('ts', 'native', 'wasm'):
        groups = collections.defaultdict(list)
        pattern = '-*.context' if context else '-*.time'
        for name in sorted(glob.glob(lane + pattern)):
            samples = collections.defaultdict(list)
            for key, start, stop, n in Windows(name).intervals:
                samples[key].append((stop - start) / n)
            if context:
                for key, values in samples.items():
                    assert len(values) == 240
                    groups[key].extend(statistics.mean(values[i:i+24]) for i in range(0, 240, 24))
                continue
            samples['p23'] = [a + b for a, b in zip(samples['store'], samples['adapter'], strict=True)]
            for key, values in samples.items():
                groups[key].append(statistics.median(values))
        for key, values in groups.items():
            if context:
                lo, _, hi = statistics.quantiles(values, method='inclusive')
            else:
                lo, hi = min(values), max(values)
            print(lane, key, *(round(v, 2) for v in (lo, statistics.median(values), hi)))


def host():
    win = Windows('up')
    by = collections.defaultdict(Counter)
    totals = Counter()
    for line in Path('up.txt').read_text().splitlines():
        tid, time, event = line.split()[:3]
        op = event.rstrip(':').split(':')[-1]
        if op == 'napi_poll':  # Linux network tracepoint in the same perf namespace
            continue
        totals[op] += 1
        key = win.lookup(float(time.rstrip(':')) * 1e6)
        if key and tid == win.pid:
            by[key][op] += 1
    print('all probes', sum(totals.values()))
    for title, groups in [('native', by), ('wasm', read('imports')['imports'])]:
        for key, counts in groups.items():
            v = Counter({k.removeprefix('__wbg_'): n/win.count[key] for k, n in counts.items()})
            print(title, key, sum(v.values()), v.most_common(12))


def js(stack):
    fn, url = stack[0]
    if fn == '(garbage collector)':
        return 'gc'
    if url.startswith('wasm:') or 'wasm-function' in fn:
        return 'wasm'
    if any(re.search('getStringFromWasm|passStringToWasm|decodeText|encodeString|TextEncoder|TextDecoder', f)
           for f, u in stack[:5]):
        return 'utf'
    if fn == 'wasm-to-js':
        return 'import'
    if '/sdk.js' in url:
        # The release glue's anonymous handles in __wbg_get_imports are import bodies.
        if fn.startswith('__w') or fn == 'handleError' or (
            not fn and len(stack) > 1 and stack[1][0].startswith(('handleError', '__wbg_'))
        ):
            return 'import'
        return 'glue'
    if '/packages/' in url:
        return 'sdk'
    return 'other'


def rust(stack):
    sym = re.sub(r'\[[a-f0-9]{16}\]', '', stack[0])
    if sym.startswith('JS:'):
        return 'jit' if '/packages/' in sym else 'host-js'
    if re.search('Scaveng|MarkCompact|GarbageCollect|Evacuate|MarkingVisitor', sym):
        return 'gc'
    if re.search(r'malloc|free@@|\bfree\b|__libc_free|_int_free|cfree|realloc|calloc|alloc::alloc::|__rust_(de)?alloc|tcache', sym):
        return 'alloc'
    if re.search('[Hh]ash', sym):
        return 'hash'
    if re.search('serde_json|JsonParser|JsonStringif|JSONParse|Stringify|JsonParse|JsonString', sym):
        return 'json'
    if re.search('validat|::admi(ssion|t)|::check_|::is_valid', sym):
        return 'valid'
    if 'sdk.node' in sym:
        return 'binding' if re.search('napi::|napi_sys|__napi|napi_register|ai_agent_sdk_native::', sym) else 'rust'
    if re.search('napi_|v8impl::', sym) or any('napi_' in s for s in stack[1:8]) and 'JS:' not in sym:
        return 'napi'
    if 'v8::' in sym or 'Builtins_' in sym:
        return 'v8'
    return 'other'


def cpu(lane):
    win = Windows(lane + '.cpu')
    groups = collections.defaultdict(Counter)
    top = collections.defaultdict(Counter)
    if lane == 'native':
        phase = None
        for line in sys.stdin:
            match = re.match(r'\s*(\d+)\s+(\d+\.\d+):', line)
            if match:
                phase = win.lookup(float(match[2])*1e6) if win.pid == match[1] else None
                frames = []
            elif not line.strip():
                if phase and frames:
                    groups[phase][rust(frames)] += 1
                    top[phase][frames[0]] += 1
                phase = None
            elif line.startswith((' ', '\t')):
                frames.append(line.strip().split(' ', 1)[-1])
    else:
        data = read(lane + '.cpuprofile')
        nodes = {n['id']: n for n in data['nodes']}
        parent = {i: n['id'] for n in nodes.values() for i in n.get('children', [])}
        t = data['startTime']
        for i, dt in zip(data['samples'], data['timeDeltas'], strict=True):
            t += dt
            phase = win.lookup(t)
            if not phase:
                continue
            stack = []
            while i:
                f = nodes[i]['callFrame']
                stack.append((f['functionName'], f['url']))
                i = parent.get(i)
            groups[phase][js(stack)] += 1
            top[phase][stack[0][0] + ' ' + stack[0][1].split('/')[-1]] += 1
    for key, counts in groups.items():
        total = sum(counts.values())
        print(lane, key, total, {k: round(100*n/total, 1) for k,n in counts.most_common()})
        for symbol, n in top[key].most_common(25):
            print(' ', n, symbol[:180])


if __name__ == '__main__':
    for mode in sys.argv[1:]:
        if mode in ('time', 'context'):
            timing(mode == 'context')
        elif mode == 'host':
            host()
        else:
            cpu(mode)
