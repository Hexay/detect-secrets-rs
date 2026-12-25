"""Random patterns, and strings that nearly match a given pattern."""
import re
from re import _constants as C
from re import _parser

LETTERS = "aabbcAB01_ -.\n"
# Characters with unusual case mappings, digits, spaces or widths.
ODD = "éÉßẞſKkKsSiIİıµμΣσς٣²\x85\xa0\x1c\u2028Ωωǅ𐐀𐐨😀-]^\\"
SYNTAX_TOKENS = [
    "a", "b", "é", "0", "1", "9", "\n", " ", "#", "(", "(", ")", ")", "[", "]", "[^", "-", "|", "*", "+", "?", "{", "}",
    "{2}", "{2,1}", "{,3}", "{1,", "{4294967295}", "{99999999999}", "^", "$", ".", "\\", "\\1", "\\2", "\\0", "\\08", "\\377",
    "\\400", "\\12", "\\x4", "\\x41", "\\u12", "\\u0041", "\\U00110000", "\\U0001F600", "\\N", "\\N{", "\\q", "\\é", "\\_",
    "\\d", "\\Z", "\\b", "[\\d-a]", "[z-a]", "[a-", "[[", "(?", "(?:", "(?P", "(?P<", "(?P<n>", "(?P<n>a)", "(?P<1>", "(?P<é>",
    "(?P<a b>", "(?P=n)", "(?P=m)", "(?P=", "(?P>", "(?#", "(?#c)", "(?(1)", "(?(2)a|b|c)", "(?(n)a)", "(?(0)", "(?(", "(?(x)",
    "(?(01)a)", "(?=", "(?!", "(?!)", "(?<=", "(?<!", "(?<", "(?<n>", "(?>", "(?i)", "(?x)", "(?i:", "(?-i:", "(?i-i:", "(?-:",
    "(?-a:", "(?au:", "(?L)", "(?a)", "(?u)", "(?ix", "(?i-", "(?z)", "(?i1)", "(?im-sx:", "(?<=a+)", "(?<=(a)\\1)", "(a)", "'", '"',
]
CATEGORY = {
    C.CATEGORY_DIGIT: "07٣", C.CATEGORY_NOT_DIGIT: "a é", C.CATEGORY_SPACE: " \t\n\xa0",
    C.CATEGORY_NOT_SPACE: "a1é", C.CATEGORY_WORD: "aZ_9é", C.CATEGORY_NOT_WORD: " -.\n😀",
}


def text(rng, size):
    pool = LETTERS if rng.random() < 0.6 else LETTERS + ODD
    return "".join(rng.choice(pool) for _ in range(rng.randrange(size)))


class Sampler:
    """Strings that follow a parsed pattern, ignoring its assertions."""

    def __init__(self, rng, pattern, flags):
        self.rng = rng
        self.tree = _parser.parse(pattern, flags)
        self.ignorecase = self.tree.state.flags & re.IGNORECASE

    def sample(self):
        self.groups = {}
        return self.seq(self.tree)

    def seq(self, tree):
        return "".join(self.node(op, av) for op, av in tree)

    def char(self, code):
        c = chr(code)
        if self.ignorecase and self.rng.random() < 0.5 and len(c.swapcase()) == 1:
            c = c.swapcase()
        return c if not 0xD800 <= ord(c) < 0xE000 else "?"

    def member(self, items):
        op, av = self.rng.choice(items)
        if op is C.LITERAL:
            return self.char(av)
        if op is C.RANGE:
            return self.char(self.rng.randint(*av))
        if op is C.CATEGORY:
            return self.rng.choice(CATEGORY[av])
        return self.rng.choice("a0 .=\"'" + ODD)

    def node(self, op, av):
        rng = self.rng
        if op is C.LITERAL:
            return self.char(av)
        if op in (C.NOT_LITERAL, C.ANY):
            return rng.choice("abc1 \"'=:")
        if op is C.IN:
            if av[0][0] is C.NEGATE:
                return rng.choice("abZ0-_ x")
            return self.member(av)
        if op is C.BRANCH:
            return self.seq(rng.choice(av[1]))
        if op is C.SUBPATTERN:
            out = self.seq(av[3])
            self.groups[av[0]] = out
            return out
        if op is C.ATOMIC_GROUP:
            return self.seq(av)
        if op in (C.MAX_REPEAT, C.MIN_REPEAT, C.POSSESSIVE_REPEAT):
            low, high, body = av
            count = rng.choice((low, low, low + 1, low + rng.randrange(4), min(high, low + 40)))
            item = self.seq(body)
            if len(item) > 8:
                return item * min(count, high, 3)
            return "".join(self.seq(body) for _ in range(min(count, high, 1100)))
        if op is C.GROUPREF:
            return self.groups.get(av, "")
        if op is C.GROUPREF_EXISTS:
            branch = av[1] if av[0] in self.groups else av[2]
            return self.seq(branch or [])
        if op in (C.ASSERT, C.ASSERT_NOT) and rng.random() < 0.2:
            return self.seq(av[1])
        return ""


def mutate(rng, s):
    for _ in range(rng.choice((0, 0, 1, 1, 2, 4))):
        i = rng.randrange(len(s) + 1)
        kind = rng.randrange(4)
        if kind == 0:
            s = s[:i] + s[i + 1:]
        elif kind == 1:
            s = s[:i] + rng.choice(LETTERS + ODD + "\"'=:()[]#/@") + s[i:]
        elif kind == 2:
            s = s[:i] + s[max(0, i - rng.randrange(1, 9)):i] + s[i:]
        else:
            s = s[:i] + s[i:i + 1].swapcase() + s[i + 1:]
    return s


class PatternMaker:
    def __init__(self, rng):
        self.rng = rng

    def make(self):
        self.groups = 0
        flags = sum(f for f in (2, 8, 16, 64, 256) if self.rng.random() < (0.35 if f == 2 else 0.12))
        out = self.alternation(self.rng.choice((1, 2, 3)))
        if self.rng.random() < 0.05:
            out = f"(?{self.rng.choice('imsxau')})" + out
        if self.rng.random() < 0.06:
            out = mutate(self.rng, out)
        return out, flags

    def alternation(self, depth):
        return "|".join(self.sequence(depth) for _ in range(self.rng.choice((1, 1, 1, 2, 3))))

    def sequence(self, depth):
        return "".join(self.item(depth) for _ in range(self.rng.choice((0, 1, 1, 2, 2, 3, 4))))

    def item(self, depth):
        atom = self.group(depth - 1) if depth and self.rng.random() < 0.45 else self.atom()
        return atom + self.quantifier() if self.rng.random() < 0.4 else atom

    def quantifier(self):
        rng = self.rng
        low = rng.randrange(3)
        base = rng.choice(("*", "+", "?", "*", "+", f"{{{low}}}", f"{{{low},}}", f"{{,{low}}}",
                           f"{{{low},{low + rng.randrange(3)}}}"))
        return base + rng.choice(("", "", "", "?", "+"))

    def literal(self):
        c = self.rng.choice("aaabbcAB01" if self.rng.random() < 0.8 else LETTERS + ODD)
        return re.escape(c)

    def atom(self):
        rng = self.rng
        kind = rng.randrange(20)
        if kind < 9:
            return self.literal()
        if kind < 12:
            return self.charset()
        if kind < 14:
            return rng.choice((r"\d", r"\w", r"\s", r"\D", r"\W", r"\S"))
        if kind < 16:
            return "."
        if kind < 18:
            return rng.choice(("^", "$", r"\b", r"\B", r"\A", r"\Z", r"\z"))
        if self.groups:
            return f"\\{rng.randint(1, self.groups)}" + rng.choice(("", "(?:)"))
        return rng.choice((r"\x61", r"\u0062", r"\101", r"\n", r"\-", "{", "}", "]"))

    def charset(self):
        rng = self.rng
        parts = []
        for _ in range(rng.choice((1, 2, 2, 3))):
            kind = rng.randrange(6)
            if kind < 3:
                parts.append(self.literal())
            elif kind < 5:
                pool = "ab01AB" if rng.random() < 0.6 else "aAzZ_09éßẞſKµΣ٣𐐀𐐨😀\u1000\uffff"
                low, high = sorted((rng.choice(pool), rng.choice(pool)))
                parts.append(f"{re.escape(low)}-{re.escape(high)}")
            else:
                parts.append(rng.choice((r"\d", r"\w", r"\s", r"\D", r"\W", r"\S", r"\v", r"\b")))
        return "[" + rng.choice(("", "", "^")) + "".join(parts) + "]"

    def group(self, depth):
        rng = self.rng
        kind = rng.randrange(17)
        if kind < 7:
            body = self.alternation(depth)
            self.groups += 1
            return f"({body})"
        if kind < 10:
            return f"(?:{self.alternation(depth)})"
        if kind == 10 and self.groups:
            gid = rng.randint(1, self.groups)
            return f"(?({gid}){self.sequence(depth)}|{self.sequence(depth)})"
        if kind == 11:
            return f"(?>{self.alternation(depth)})"
        if kind == 12:
            return f"(?{rng.choice(('i', '-i', 'a', 's', 'm-s', 'x', 'u', 'ai'))}:{self.alternation(depth)})"
        look = rng.choice(("?=", "?!", "?<=", "?<!"))
        body = self.atom() if "<" in look and rng.random() < 0.7 else self.alternation(depth)
        return f"({look}{body})"
