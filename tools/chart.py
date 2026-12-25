"""Draws docs/benchmark.svg from docs/benchmark.json: one transparent image that follows the reader's colour scheme."""
import json
from pathlib import Path

DOCS = Path(__file__).resolve().parent.parent / 'docs'
PANELS = [('wall_s', 'Scan time'), ('memory_mb', 'Peak memory')]
PREFIXES = ('Lightning-AI-', 'MultiQC-', 'Shopify-', 'DataDog-', 'mozilla-', 'docling-project-')
NAMES = {'python': 'detect-secrets 1.5.0 (Python)', 'rust': 'detect-secrets-rs'}
WIDTH, LEFT, PANEL, GAP, TOP, ROW, BAR = 880, 110, 300, 100, 88, 48, 14
STYLE = '''<style>
text{font:13px system-ui,-apple-system,Segoe UI,Helvetica,Arial,sans-serif;fill:#52514e}
.title{font-size:15px;font-weight:600;fill:#0b0b0b}
.rust-value{font-weight:600;fill:#0b0b0b}
.note{font-size:12px;font-weight:400;fill:#75736e}
.python{fill:#898781}
.rust{fill:#2a78d6}
.axis{stroke:#c3c2b7}
@media (prefers-color-scheme:dark){
text{fill:#c3c2b7}
.title,.rust-value{fill:#f0efec}
.note{fill:#98968f}
.python{fill:#6e6d68}
.rust{fill:#3987e5}
.axis{stroke:#383835}
}
</style>'''


def label(metric, value):
    if metric == 'memory_mb':
        return f'{value:.0f} MB'
    return f'{value * 1000:.0f} ms' if value < 1 else f'{value:.1f} s'


def bar(x, y, width, name):
    r = min(4, width / 2)
    return (f'<path class="{name}" d="M{x} {y}h{width - r:.2f}q{r:.2f} 0 {r:.2f} {r:.2f}v{BAR - 2 * r:.2f}'
            f'q0 {r:.2f} {-r:.2f} {r:.2f}h{r - width:.2f}z"/>')


def text(x, y, content, style='', extra=''):
    return f'<text class="{style}" x="{x:.1f}" y="{y}" {extra}>{content}</text>'


def draw(data):
    rows = sorted(data['results'], key=lambda row: row['python']['wall_s'])
    height = TOP + ROW * len(rows)
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" viewBox="0 0 {WIDTH} {height}" role="img">',
           '<title>Scan time and peak memory, Python and Rust</title>', STYLE]
    for x, name in ((LEFT, 'python'), (LEFT + 230, 'rust')):
        out += [f'<rect class="{name}" x="{x}" y="4" width="12" height="12" rx="2"/>', text(x + 18, 15, NAMES[name])]
    for index, (metric, title) in enumerate(PANELS):
        left = LEFT + index * (PANEL + GAP)
        scale = PANEL / max(row[name][metric] for row in rows for name in NAMES)
        out.append(text(left, 58, f'{title}<tspan class="note" dx="10">lower is better</tspan>', 'title'))
        out.append(f'<path class="axis" d="M{left - .5} {TOP - 10}V{height - 8}"/>')
        for number, row in enumerate(rows):
            y = TOP + number * ROW
            if index == 0:
                repo = next(row['repo'].removeprefix(p) for p in PREFIXES if row['repo'].startswith(p))
                out.append(text(LEFT - 12, y + BAR + 5, repo, extra='text-anchor="end"'))
            for offset, name in enumerate(NAMES):
                value = row[name][metric]
                top = y + offset * (BAR + 2)
                out.append(bar(left, top, value * scale, name))
                out.append(text(left + value * scale + 6, top + 11.5, label(metric, value), f'{name}-value'))
    return '\n'.join([*out, '</svg>\n'])


(DOCS / 'benchmark.svg').write_text(draw(json.loads((DOCS / 'benchmark.json').read_text())))
