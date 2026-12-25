"""Draws docs/benchmark-{light,dark}.svg from docs/benchmark.json."""
import json
from pathlib import Path

DOCS = Path(__file__).resolve().parent.parent / 'docs'
THEMES = {
    'light': {'surface': '#ffffff', 'text': '#191919', 'muted': '#666666', 'axis': '#d9d9d9', 'python': '#f47230', 'rust': '#257de0'},
    'dark': {'surface': '#191919', 'text': '#efefef', 'muted': '#9c9c9c', 'axis': '#3d3d3d', 'python': '#e76624', 'rust': '#338ced'},
}
PANELS = [('wall_s', 'Scan time'), ('memory_mb', 'Peak memory')]
PREFIXES = ('Lightning-AI-', 'MultiQC-', 'Shopify-', 'DataDog-', 'mozilla-', 'docling-project-')
NAMES = {'python': 'detect-secrets 1.5.0 (Python)', 'rust': 'detect-secrets-rs'}
WIDTH, LEFT, PANEL, GAP, TOP, ROW, BAR = 880, 130, 290, 90, 108, 48, 14


def label(metric, value):
    if metric == 'memory_mb':
        return f'{value:.0f} MB'
    return f'{value * 1000:.0f} ms' if value < 1 else f'{value:.1f} s'


def bar(x, y, width, color):
    r = min(4, width / 2)
    return (f'<path fill="{color}" d="M{x} {y}h{width - r:.2f}q{r:.2f} 0 {r:.2f} {r:.2f}v{BAR - 2 * r:.2f}'
            f'q0 {r:.2f} {-r:.2f} {r:.2f}h{r - width:.2f}z"/>')


def text(x, y, content, color, size=13, extra=''):
    return f'<text x="{x:.1f}" y="{y}" fill="{color}" font-size="{size}" {extra}>{content}</text>'


def draw(data, theme):
    rows = sorted(data['results'], key=lambda row: row['python']['wall_s'])
    height = TOP + ROW * len(rows) + 14
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {height}" role="img" '
           'font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif">',
           '<title>Scan time and peak memory, Python and Rust</title>',
           f'<rect width="{WIDTH}" height="{height}" rx="8" fill="{theme["surface"]}"/>']
    for x, name in ((LEFT, 'python'), (LEFT + 250, 'rust')):
        out += [f'<rect x="{x}" y="22" width="12" height="12" rx="3" fill="{theme[name]}"/>', text(x + 20, 33, NAMES[name], theme['text'])]
    for index, (metric, title) in enumerate(PANELS):
        left = LEFT + index * (PANEL + GAP)
        scale = PANEL / max(row[name][metric] for row in rows for name in NAMES)
        caption = f'<tspan dx="10" fill="{theme["muted"]}" font-size="12" font-weight="400">lower is better</tspan>'
        out.append(text(left, 78, title + caption, theme['text'], 15, 'font-weight="600"'))
        out.append(f'<path stroke="{theme["axis"]}" d="M{left - .5} {TOP - 10}V{height - 14}"/>')
        for number, row in enumerate(rows):
            y = TOP + number * ROW
            if index == 0:
                repo = next(row['repo'].removeprefix(p) for p in PREFIXES if row['repo'].startswith(p))
                out.append(text(LEFT - 12, y + BAR + 5, repo, theme['text'], 13, 'text-anchor="end"'))
            for offset, name in enumerate(NAMES):
                value = row[name][metric]
                top = y + offset * (BAR + 2)
                out.append(bar(left, top, value * scale, theme[name]))
                out.append(text(left + value * scale + 6, top + 11, label(metric, value), theme['text'], 12))
    return '\n'.join([*out, '</svg>\n'])


def main():
    data = json.loads((DOCS / 'benchmark.json').read_text())
    for name, theme in THEMES.items():
        (DOCS / f'benchmark-{name}.svg').write_text(draw(data, theme))


main()
