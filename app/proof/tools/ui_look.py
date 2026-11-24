"""Development aid: open the overlays and the first-run card, and take pictures."""
import time
from ui_common import Keys, app, chord, errors, give_keyboard_focus, go, js, keys, shot

with app() as d:
    print("focus", give_keyboard_focus(d))
    chord(d, Keys.CONTROL, "k"); shot(d, "look-jump-empty.png")
    keys(d, "blue"); time.sleep(0.2); shot(d, "look-jump-blue.png")
    print(js(d, "return [...document.querySelectorAll('.pp-jump__group, .pp-jump__row')].map((e) => e.classList.contains('pp-jump__group') ? '# ' + e.textContent : (e.getAttribute('aria-selected') === 'true' ? '> ' : '  ') + e.querySelector('.pp-jump__title').textContent + ' | ' + e.querySelector('.pp-jump__sub').textContent)"))
    print("timings", js(d, "return window.__ppProof.jumpTimings"))
    keys(d, Keys.ESCAPE)
    js(d, "document.querySelector('.pp-transport__open').click()"); time.sleep(0.5); shot(d, "look-np.png")
    js(d, "document.querySelector('.pp-np__bar [aria-label=Queue]').click()"); time.sleep(0.5); shot(d, "look-np-queue.png")
    keys(d, Keys.ESCAPE); keys(d, Keys.ESCAPE)
    go(d, "/tracks"); time.sleep(0.5)
    js(d, "const r = document.querySelectorAll('.pp-table__body .pp-table__row')[3].getBoundingClientRect(); document.querySelectorAll('.pp-table__body .pp-table__row')[3].dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: r.left + 200, clientY: r.top + 10, button: 2 }))")
    time.sleep(0.3); shot(d, "look-menu.png")
    print("errors", errors(d))
with app(scenario="firstrun") as d:
    time.sleep(0.6); print(js(d, "return location.pathname")); shot(d, "look-welcome.png")
    js(d, "document.querySelector('form .pp-btn--primary').click()"); time.sleep(0.4); shot(d, "look-welcome-missing.png")
    print("errors", errors(d))
