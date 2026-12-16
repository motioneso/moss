"""Module-isolation control for the proactive scan providers (part 6u28b).

The providers in the shell app may reach calendar, notes and email data only through
`installer.call`. This check fails if the provider source names a database table, holds a
database handle, or runs SQL. Usage: python3 -I isolation_check.py [path] (default: the providers file).
"""
import re
import sys
from pathlib import Path

DEFAULT = Path(__file__).resolve().parents[2] / 'shell/app/src/proactive_sources.rs'
BANNED = {
    'a table name': re.compile(r'\bapp\.[a-z_]+'),
    'a database handle': re.compile(r'tokio_postgres|deadpool|\bsqlx\b|\bClient\b|\bPool\b'),
    'raw SQL': re.compile(r'(?i)\b(select\s+.+\s+from|insert\s+into|update\s+\w+\s+set|delete\s+from)\b'),
}


def violations(text):
    out = []
    for n, line in enumerate(text.splitlines(), 1):
        code = line.split('//', 1)[0]
        for what, rx in BANNED.items():
            if rx.search(code):
                out.append((n, what, line.strip()))
    return out


def main(argv):
    path = Path(argv[1]) if len(argv) > 1 else DEFAULT
    text = path.read_text()
    bad = violations(text)
    uses_call = 'installer' in text and '.call(' in text
    for n, what, line in bad:
        print(f'FAIL {path.name}:{n} {what}: {line}')
    if not uses_call:
        print('FAIL the providers do not go through installer.call')
    if bad or not uses_call:
        return 1
    print(f'PASS {path.name}: no table, handle or SQL; reads go through installer.call')
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
