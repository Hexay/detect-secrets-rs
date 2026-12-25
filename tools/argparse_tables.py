"""Regenerates the Unicode tables of crates/pyargparse; run with Python 3.14."""
import pathlib
import unicodedata

SRC = pathlib.Path(__file__).resolve().parent.parent / 'crates/pyargparse/src'


def write(name: str, comment: str, items: list) -> None:
    lines = [' '.join(f'{item},' for item in items[i:i + 8]) for i in range(0, len(items), 8)]
    (SRC / name).write_text('\n'.join([f'// {comment}', '[', *(f'    {line}' for line in lines), ']', '']))


def unprintable_ranges() -> list:
    ranges = []
    for code in range(0x110000):
        if chr(code).isprintable():
            continue
        if ranges and ranges[-1][1] == code - 1:
            ranges[-1][1] = code
        else:
            ranges.append([code, code])
    return ranges


def main() -> None:
    zeros = [c for c in range(0x80, 0x110000) if chr(c).isdecimal() and unicodedata.decimal(chr(c)) == 0]
    write('decimal_zeros.in', 'Non-ASCII decimal zeros; the digits 1-9 follow each.', [f'{c:#x}' for c in zeros])
    ranges = [f'({a:#x}, {b:#x})' for a, b in unprintable_ranges()]
    write('unprintable.in', 'Inclusive ranges where `str.isprintable` is false.', ranges)


if __name__ == '__main__':
    main()
