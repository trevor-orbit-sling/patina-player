"""Refresh the native copies from the master sprite and the app's locked pnpm packages.
Usage: python3 import-assets.py path/to/app/node_modules (requires fonttools[woff]).
"""
import re
import sys
from pathlib import Path
from fontTools.ttLib import TTFont

crate = Path(__file__).resolve().parents[1]
repo = crate.parents[1]
modules = Path(sys.argv[1])
icons = []
sprite = (repo / "design/src/icons.svg").read_text()
for name, body in re.findall(r'<symbol id="i-([^"]+)"[^>]*>(.*?)</symbol>', sprite):
    fill = "currentColor" if name in {"play", "pause", "skip-forward", "skip-back"} else "none"
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="{fill}" '
           f'stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{body}</svg>\n')
    (crate / f"assets/icons/{name}.svg").write_text(svg)
    icons.append(f'    out property <image> {name}: @image-url("../assets/icons/{name}.svg");')
    if name == "heart":
        (crate / "assets/icons/heart-filled.svg").write_text(svg.replace('fill="none"', 'fill="currentColor"'))
        icons.append('    out property <image> heart-filled: @image-url("../assets/icons/heart-filled.svg");')
(crate / "ui/icons.slint").write_text("export global Icons {\n" + "\n".join(icons) + "\n}\n")

imports, families, labels = [], [], []
for sheet in sorted((repo / "app/src/lib/theme/fonts").glob("*.css")):
    family = None
    for path in re.findall(r"url\('([^']+\.woff2)'\)", sheet.read_text()):
        font = TTFont(modules / path, recalcTimestamp=False)
        family = font["name"].getBestFamilyName()
        name = Path(path).stem + ".ttf"
        font.flavor = None
        font.save(crate / "assets/fonts" / name)
        imports.append(f'import "../assets/fonts/{name}";')
    label = re.search(r"font-family: '([^']+)'", sheet.read_text()).group(1).removesuffix(" Variable")
    labels.append(f'"{label}"')
    families.append(f'"{family}"')
(crate / "ui/fonts.slint").write_text("\n".join(imports) + "\n\nexport global Fonts {\n"
    '    out property <[string]> names: ["System",\n        ' + ",\n        ".join(families) + "];\n"
    + '    out property <[string]> labels: ["System",\n        ' + ",\n        ".join(labels) + "];\n}\n")
