"""Assemble design/master.html (one self-contained file, no network) from design/src/.

Run:  python3 design/build.py
"""
from pathlib import Path

here = Path(__file__).parent
src = here / "src"
html = (src / "master.html").read_text()
for mark, name in {
    "/*__TOKENS__*/": "tokens.css", "/*__APP__*/": "app.css", "/*__PAGE__*/": "page.css",
    "/*__ONBOARDING_SETTINGS__*/": "onboarding-settings.css",
    "/*__ONBOARDING_JS__*/": "onboarding-settings.js",
    "<!--__ICONS__-->": "icons.svg", "/*__SCHEMES__*/": "schemes.json", "/*__DATA__*/": "data.js", "/*__JS__*/": "app.js",
}.items():
    assert mark in html, mark
    html = html.replace(mark, (src / name).read_text().strip())
(here / "master.html").write_text(html)
print(f"wrote {here / 'master.html'} ({len(html) // 1024} KB)")
