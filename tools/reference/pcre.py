#!/usr/bin/env python3
"""Compares the find dialect with PCRE2, which 1.1.1 used.

pcre.py corpus DIR OUT      the patterns and subjects of PCRE2's own testdata, one line each
pcre.py random SEED N OUT   made-up ones
pcre.py compare IN REF PORT [n]
"""
import random, re, sys

def unescape(s):
    out, i = bytearray(), 0
    while i < len(s):
        c = s[i]
        if c != '\\' or i + 1 >= len(s):
            out += c.encode(); i += 1; continue
        n = s[i + 1]; i += 2
        simple = dict(n='\n', r='\r', t='\t', f='\f', a='\a', e='\x1b', b='\b', v='\v')
        if n in simple: out += simple[n].encode()
        elif n == '=': break
        elif n == 'x':
            m = re.match(r'\{([0-9A-Fa-f]+)\}', s[i:]) or re.match(r'([0-9A-Fa-f]{1,2})', s[i:])
            if not m: raise ValueError
            out += chr(int(m[1], 16)).encode(); i += m.end()
        elif n == 'o':
            m = re.match(r'\{([0-7]+)\}', s[i:])
            if not m: raise ValueError
            out += chr(int(m[1], 8)).encode(); i += m.end()
        elif n in '01234567':
            m = re.match(r'[0-7]{0,2}', s[i:]); out += chr(int(n + m[0], 8)).encode(); i += m.end()
        elif n.isalnum() or n == '[': raise ValueError
        else: out += n.encode()
    return bytes(out)

def corpus(where, out):
    seen, n = set(), 0
    with open(out, 'w') as o:
        for k in (1, 2, 4, 5, 7):
            lines = open(f'{where}/testinput{k}', 'rb').read().decode('utf-8', 'replace').split('\n')
            i = 0
            while i < len(lines):
                l = lines[i]; i += 1
                if not l.strip() or l[0] in '#\\' or l[0].isspace(): continue
                d = l[0]; text = l[1:]
                def end(t):
                    j = 0
                    while j < len(t):
                        if t[j] == '\\': j += 2; continue
                        if t[j] == d: return j
                        j += 1
                    return -1
                while end(text) < 0 and i < len(lines): text += '\n' + lines[i]; i += 1
                e = end(text)
                if e < 0: continue
                pattern, flags = text[:e], text[e + 1:].strip()
                subjects = []
                while i < len(lines) and lines[i].strip():
                    s = lines[i].strip(); i += 1
                    if s.startswith('\\=') : continue
                    try: subjects.append(unescape(s))
                    except (ValueError, OverflowError): pass
                    except UnicodeEncodeError: pass
                m = re.match(r'[imsxUJn]*', flags)
                rest = flags[m.end():].strip(',')
                ok = {'', 'g', 'utf', 'ucp', 'B', 'I', 'aftertext', 'no_start_optimize', 'mark', 'dupnames', 'no_auto_possess', 'allcaptures', 'info', 'g,aftertext'}
                if any(r not in ok for r in rest.split(',')) : continue
                f = m[0]
                inline = ''.join(c for c in f if c != 'i')
                if inline: pattern = f'(?{inline})' + pattern
                if '\ufffd' in pattern: continue
                for s in subjects:
                    row = f"{pattern.encode().hex()}\t{'i' if 'i' in f else ''}\t{s.hex()}"
                    if row not in seen:
                        seen.add(row); o.write(row + '\n'); n += 1
    print(n)

def made(seed, count, out):
    r = random.Random(seed)
    letters = ['a', 'b', 'c', 'A', 'B', 'é', 'É', 'ệ', '1', '2', ' ', '_', '-', '.', '\t', 'ß', 'σ', 'ς', '🧪', '(', '[', '&', '~', '٣']
    atoms = ['a', 'b', 'c', 'A', 'é', 'ệ', '1', '-', '&&', '~~', '--', '#', ' ', '.', r'\d', r'\w', r'\s', r'\h', r'\H', r'\v', r'\V', r'\N', r'\R', r'\D', r'\W', r'\S',
             r'\b', r'\B', '^', '$', r'\A', r'\z', r'\Z', r'\G', r'\x41', r'\x{e9}', r'\o{101}', r'\101', r'\t', r'\.', r'\(', r'\<', r'\>', r'\-', r'\_', r'\p{L}', r'\pL', r'\p{^L}', r'\P{Lu}',
             r'\Qa.b\E', r'\Q[\E', '{', '}', ']', '{a}', '', r'\x{1f9ea}', r'\p{Greek}', r'\K', '(?i)', '(?s)', '(?x)', '(?-i)', '(?#c)']
    items = ['a', 'b', 'a-c', 'é', 'à-ỹ', '1', '-', '&&', '&', '~~', '^', '[', '.', r'\]', r'\\', r'\d', r'\w', r'\h', r'\H', r'\s', r'\S', r'\W', '[:alpha:]', '[:^digit:]', '[:upper:]', '[:punct:]', '[:space:]', r'\x41-\x43', r'\Qa]\E', r'\b', r'\-', '#', ' ', r'\p{Lu}', r'\P{L}', r'\v', '--', '|', '(', '$']
    def cls():
        c = r.choice(['[', '[', '[^']) + r.choice(['', '', '', ']'])
        return c + ''.join(r.choice(items) for _ in range(r.randint(1, 4))) + ']'
    groups = [0]
    def expr(depth):
        def piece():
            x = r.random()
            if depth and x < .22:
                o = r.choice(['(', '(', '(', '(?:', '(?:', '(?>', '(?=', '(?!', '(?i:', '(?x: '])
                if o == '(': groups[0] += 1
                p = o + expr(depth - 1) + ')'
            elif x < .27: p = r.choice(['(?<=', '(?<!']) + r.choice(['a', 'b|c', 'é', r'\d', r'\s', '^', 'ab']) + ')'
            elif x < .42: p = cls()
            elif x < .46 and groups[0]: p = r.choice([r'\%d', r'\g{%d}', r'(?%d)', r'\g<%d>', r'(?(%d)a|b)']) % r.randint(1, groups[0])
            else: p = r.choice(atoms)
            if r.random() < .3: p += r.choice(['*', '+', '?', '*?', '+?', '??', '*+', '++', '{2}', '{1,2}', '{0,1}', '{2,}', '{,2}'])
            return p
        return '|'.join(''.join(piece() for _ in range(r.randint(0, 4))) for _ in range(r.choice([1, 1, 1, 2, 3])))
    with open(out, 'w') as o:
        for _ in range(count):
            groups[0] = 0
            p = expr(2)
            f = r.choice(['', '', 'i'])
            for _ in range(2):
                s = ''.join(r.choice(letters) for _ in range(r.randint(0, 12)))
                o.write(f'{p.encode().hex()}\t{f}\t{s.encode().hex()}\n')

def compare(a, ref, port, show):
    rows = list(zip(open(a), open(ref), open(port)))
    kinds = {}
    for q, x, y in rows:
        p, f, s = q.rstrip('\n').split('\t')
        x, y = x.rstrip('\n'), y.rstrip('\n')
        spans = lambda t: [m.split(',')[0] for m in t.split()[1:]]
        norm = lambda t: ' '.join(m.rstrip(',') for m in t.split())
        if x[0] == 'E' and y[0] == 'E': k = 'both refuse'
        elif x[0] == 'E': k = 'only here'
        elif y[0] == 'E': k = 'refused here'
        elif '!' in x or '!' in y: k = 'too long'
        elif norm(x) == norm(y): k = 'same'
        elif spans(x) == spans(y): k = 'other groups'
        else: k = 'OTHER'
        kinds.setdefault(k, []).append((bytes.fromhex(p).decode(), f, bytes.fromhex(s).decode('utf-8', 'replace'), x, y))
    print({k: len(v) for k, v in kinds.items()}, 'of', len(rows))
    for k in ('OTHER', 'other groups', 'refused here', 'only here'):
        seen = set()
        for p, f, s, x, y in kinds.get(k, []):
            if p in seen or len(seen) >= show: continue
            seen.add(p); print(f'-- {k}: {p!r} {f} in {s!r}\n   ref  {x[:200]}\n   port {y[:200]}')

c = sys.argv
if c[1] == 'corpus': corpus(c[2], c[3])
elif c[1] == 'random': made(int(c[2]), int(c[3]), c[4])
else: compare(c[2], c[3], c[4], int(c[5]) if len(c) > 5 else 10)
