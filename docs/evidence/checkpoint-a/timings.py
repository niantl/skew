"""Stage times of the 40 runs, from the trace files, in milliseconds. Usage: timings.py <runs folder> <run outputs>..."""
import collections, json, pathlib, re, statistics, sys

stages = collections.defaultdict(list)
for trace in sorted(pathlib.Path(sys.argv[1]).glob("*/traces/*.json")):
    seen_start = False
    for t in json.loads(trace.read_text())["trace"]["timings"]:
        stages[t["stage"]].append(t["ms"])
for output in sys.argv[2:]:
    for stage, total in re.findall(r"^time (session|finish): 1 times, .* total (\d+) ms", pathlib.Path(output).read_text(), re.M):
        stages[stage].append(int(total))
    for total in re.findall(r"^time template: 2 times, .* total (\d+) ms", pathlib.Path(output).read_text(), re.M):
        stages["two templates"].append(int(total))
print(f"{'stage':<14} {'samples':>7} {'median':>7} {'95th':>7} {'max':>7}")
for stage, ms in sorted(stages.items()):
    ms.sort()
    print(f"{stage:<14} {len(ms):>7} {statistics.median(ms):>7.0f} {ms[int(len(ms) * 0.95) - (len(ms) * 0.95 == int(len(ms) * 0.95))]:>7} {ms[-1]:>7}")
