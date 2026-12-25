"""CPU time, wall time and peak memory of Python and the port, counting all worker processes.

    bench.py REPO... [--cores N] [--runs N] [--save docs/benchmark.json]

Each value is the median of the runs. CPU comes from `perf stat`, which follows children. Memory is the highest
sampled sum of proportional set sizes.
"""
import argparse
import json
import os
import statistics
import subprocess
import tempfile
import threading
import time
from pathlib import Path

from corpus import CORPUS, ROOT

PROGRAMS = {'python': ROOT / 'oracle/venv-plain/bin/detect-secrets', 'rust': ROOT / 'target/release/detect-secrets'}
SAMPLE_EVERY = {'python': 0.1, 'rust': 0.002}


def descendants(root):
    children = {}
    for entry in os.scandir('/proc'):
        if entry.name.isdigit():
            try:
                stat = Path(entry.path, 'stat').read_text()
            except OSError:
                continue
            children.setdefault(int(stat.rsplit(')', 1)[1].split()[1]), []).append(int(entry.name))
    pending, out = [root], []
    while pending:
        found = children.get(pending.pop(), [])
        out += found
        pending += found
    return out


def memory(pids):
    total = 0
    for pid in pids:
        try:
            lines = Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines()
        except OSError:
            continue
        total += sum(int(line.split()[1]) for line in lines if line.startswith('Pss:'))
    return total


def measure(name, repo, cores):
    peaks, done = [0], threading.Event()

    def sample():
        while not done.wait(SAMPLE_EVERY[name]):
            peaks.append(memory(descendants(process.pid)))

    with tempfile.NamedTemporaryFile('r') as report:
        perf = ['perf', 'stat', '-x', ',', '-e', 'task-clock:u', '-o', report.name]
        start = time.monotonic()
        process = subprocess.Popen([*perf, PROGRAMS[name], '-c', str(cores), 'scan', '--no-verify'], cwd=repo,
                                   stdout=subprocess.DEVNULL)
        sampler = threading.Thread(target=sample)
        sampler.start()
        code = process.wait()
        wall = time.monotonic() - start
        done.set()
        sampler.join()
        assert code == 0, (name, repo, code)
        cpu = next(float(line.split(',')[0]) for line in report if 'task-clock' in line) / 1000
    return cpu, wall, max(peaks) / 1024


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('repos', nargs='+')
    parser.add_argument('--cores', type=int, default=4)
    parser.add_argument('--runs', type=int, default=3)
    parser.add_argument('--save', type=Path)
    args = parser.parse_args()
    rows = []
    for repo in args.repos:
        row = {'repo': repo}
        for name in PROGRAMS:
            runs = [measure(name, CORPUS / repo, args.cores) for _ in range(args.runs)]
            cpu, wall, peak = (statistics.median(values) for values in zip(*runs))
            row[name] = {'cpu_s': round(cpu, 3), 'wall_s': round(wall, 3), 'memory_mb': round(peak, 1)}
            walls = ' '.join(f'{run[1]:.3f}' for run in runs)
            print(f'{repo:32} {name:7} cpu {cpu:8.2f} s  wall {wall:7.3f} s  memory {peak:6.1f} MB  walls {walls}', flush=True)
        rows.append(row)
    if args.save:
        args.save.write_text(json.dumps({'cores': args.cores, 'runs': args.runs, 'results': rows}, indent=2) + '\n')


main()
