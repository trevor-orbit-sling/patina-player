"""Quick look at every page in the release window. Not a proof: a development aid."""
import sys, time
from ui_common import app, errors, go, js, shot

PAGES = ["/", "/albums", "/artists", "/album-artists", "/genres", "/playlists", "/tracks", "/album?id=a40", "/artist?id=ar30", "/playlist?id=p3", "/settings?section=server", "/mini"]
with app(scenario=sys.argv[1] if len(sys.argv) > 1 else None) as d:
    for path in PAGES:
        go(d, path, 0.8)
        name = path.strip("/").replace("?", "-").replace("=", "-") or "home"
        print(path, js(d, "return [document.title, document.querySelectorAll('.pp-virtual__item').length, document.querySelectorAll('.pp-virtual__item[data-loaded]').length, document.querySelector('.pp-page-head__count')?.textContent]"), shot(d, f"smoke-{name}.png"))
    print("errors:", errors(d))
