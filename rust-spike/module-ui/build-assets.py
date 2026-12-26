#!/usr/bin/env python3
"""Build the shared module stylesheet from authored Park Press sources, not copied rules."""
from pathlib import Path
import base64
import re
import shutil
import sys

ROOT = Path(__file__).resolve().parents[2]
IMPORT = re.compile(r'@import\s+"([^"]+)";')


def flatten(path: Path, seen: set[Path]) -> str:
    path = path.resolve()
    if path in seen:
        return ""
    seen.add(path)
    return IMPORT.sub(lambda m: flatten(path.parent / m.group(1), seen), path.read_text())


def build(out: Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    seen: set[Path] = set()
    css = "\n".join(flatten(p, seen) for p in [
        ROOT / "apps/web/src/styles/boot.css",
        ROOT / "packages/ui/src/styles.css",
        ROOT / "apps/web/src/styles/components-forms.css",
        ROOT / "apps/web/src/styles/settings.css",
        ROOT / "apps/web/src/styles/kit-tasks.css",
        ROOT / "rust-spike/module-ui/web/base.css",
        ROOT / "rust-spike/module-ui/web/dialog.css",
        ROOT / "rust-spike/module-ui/web/document.css",
    ])
    css = css.replace('url("/fonts/', 'url("/module-shared/fonts/')
    # A module screen may load pictures only from its own package or inline.
    art = base64.b64encode((ROOT / "apps/web/public/textures/hero-contours.svg").read_bytes())
    css = css.replace(
        'url("/textures/hero-contours.svg")', f'url("data:image/svg+xml;base64,{art.decode()}")'
    )
    (out / "park-press.css").write_text(css)
    shutil.copytree(ROOT / "apps/web/public/fonts", out / "fonts", dirs_exist_ok=True)


if __name__ == "__main__":
    build(Path(sys.argv[1]))
