"""CPU time, wall time and peak memory of Python and the port, counting all worker processes.

    bench.py REPO... [--cores N]

CPU comes from `perf stat`, which follows children. Memory is the highest sampled sum of proportional set sizes.
"""
import argparse
import os
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CORPUS = Path('/srv/agents/work/r3/clones')
PROGRAMS = {'python': ROOT / 'oracle/venv-plain/bin/detect-secrets', 'rust': ROOT / 'target/release/detect-secrets'}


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
        out += children.get(pending[-1], [])
        pending += children.get(pending.pop(), [])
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


def measure(program, repo, cores):
    with tempfile.NamedTemporaryFile('r') as report:
        command = ['perf', 'stat', '-x', ',', '-e', 'task-clock:u', '-o', report.name, program, '-c', str(cores), 'scan', '-n']
        start = time.monotonic()
        process = subprocess.Popen(command, cwd=repo, stdout=subprocess.DEVNULL)
        peak = 0
        while process.poll() is None:
            peak = max(peak, memory(descendants(process.pid)))
            time.sleep(0.002 if program == PROGRAMS['rust'] else 0.1)
        wall = time.monotonic() - start
        cpu = next(float(line.split(',')[0]) for line in report if 'task-clock' in line) / 1000
    return cpu, wall, peak / 1024


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('repos', nargs='+')
    parser.add_argument('--cores', type=int, default=4)
    args = parser.parse_args()
    for repo in args.repos:
        results = {name: measure(program, CORPUS / repo, args.cores) for name, program in PROGRAMS.items()}
        for name, (cpu, wall, peak) in results.items():
            print(f'{repo:32} {name:7} cpu {cpu:8.2f} s  wall {wall:7.2f} s  memory {peak:6.1f} MB', flush=True)
        ratios = [a / b if b else float('inf') for a, b in zip(results['python'], results['rust'])]
        print(f'{"":32} ratio   cpu {ratios[0]:7.0f}x   wall {ratios[1]:6.0f}x   memory {ratios[2]:5.1f}x', flush=True)


main()
