"""Exercise the production SDK entrypoint with a local CAF player double."""
from time import sleep


def check(url):
    from browser_harness.helpers import cdp, goto_url, js, wait_for_load

    hook = cdp("Page.addScriptToEvaluateOnNewDocument", source="""
      window.listeners = {};
      const replacing = () => { throw Error('CAF is replacing its media element'); };
      const player = {
        addEventListener: (type, fn) => listeners[type] = fn,
        getDurationSec: replacing, getCurrentTimeSec: replacing, getQueueManager: replacing,
        getMediaInformation: replacing, getPlayerState: replacing
      };
      const context = { getPlayerManager: () => player, start() {} };
      window.cast = {framework: {
        CastReceiverContext: {getInstance: () => context}, CastReceiverOptions: class {},
        events: {EventType: {MEDIA_STATUS:'status', MEDIA_INFORMATION_CHANGED:'info', TIME_UPDATE:'time'}},
        messages: {Command: {}}
      }};
      // Satisfy only the CAF SDK tag locally. All receiver modules run normally.
      const append = Element.prototype.append;
      Element.prototype.append = function(...nodes) {
        if (nodes[0]?.src === 'http://www.gstatic.com/cast/sdk/libs/caf_receiver/v3/cast_receiver_framework.js') {
          queueMicrotask(() => nodes[0].onload());
        } else {
          append.apply(this, nodes);
        }
      };
    """)["identifier"]
    try:
        goto_url(url + "/index.html")
        wait_for_load()
        assert js("""(() => {
          listeners.info(); listeners.time();
          window.load = (id, customData) => listeners.status({mediaStatus: {playerState:'PLAYING',
            media:{contentId:id, metadata:{title:'Ħarbour', images:[{url:'mock/night-ferry.webp'}]},
              duration:60, customData}}});
          load('theme', {font:'Inter', radius:24, accent:'#ff0000', theme:{
            surface:'#292333', onSurface:'#fff1fb', onSurfaceVariant:'#ddccdd', primary:'#edbada'}});
          return true;
        })()""")
        assert js("""document.fonts.ready.then(() => {
          const style = s => getComputedStyle(document.querySelector(s));
          return style('.title').fontFamily.startsWith('Inter') &&
            document.fonts.check('700 28px Inter','Ħarbour') &&
            Math.abs(parseFloat(style('.sleeve').borderRadius) - 2.4 * parseFloat(style('html').fontSize)) < .01 &&
            style('.scene').backgroundColor === 'rgb(41, 35, 51)' &&
            style('.title').color === 'rgb(255, 241, 251)' &&
            style('.times').color === 'rgb(221, 204, 221)' &&
            style('.state').color === 'rgb(237, 186, 218)';
        })""")
        js("""load('defaults', {font:'url(https://invalid.example)', radius:'20px',
             theme:{surface:'url(https://invalid.example)', primary:'red'}})""")
        for _ in range(100):
            if js("document.querySelectorAll('.scene').length === 1 && !document.querySelector('.scene').style.getPropertyValue('--font')"):
                break
            sleep(.03)
        assert js("""(() => {
          const scene = document.querySelector('.scene');
          return document.querySelectorAll('.scene').length === 1 &&
            getComputedStyle(scene).fontFamily.includes('Noto Sans') &&
            getComputedStyle(scene).backgroundColor === 'rgb(14, 21, 19)' &&
            Math.abs(parseFloat(getComputedStyle(scene.querySelector('.sleeve')).borderRadius) -
              1.2 * parseFloat(getComputedStyle(document.documentElement).fontSize)) < .01;
        })()""")
        print("CAF getter failures contained, theme roles and font applied, invalid fields reset on next LOAD")
    finally:
        cdp("Page.removeScriptToEvaluateOnNewDocument", identifier=hook)
