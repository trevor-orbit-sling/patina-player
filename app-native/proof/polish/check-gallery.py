"""Run with browser-harness in a private Chromium session to audit every gallery choice."""

from pathlib import Path

tab = new_tab()
try:
    activate_tab(tab)
    path = Path.cwd() / "app-native/proof/polish/index.html"
    goto_url(path.as_uri())
    assert js("document.querySelectorAll('#screen option').length") == 40
    for mode in ("light", "dark", "black"):
        for size in ("1280x800", "1744x921"):
            js(
                f"document.querySelector('#mode').value='{mode}';document.querySelector('#size').value='{size}'"
            )
            result = js("""(async () => {
                const screens = document.querySelector('#screen');
                let checked = 0;
                for(const option of screens.options) {
                    screens.value = option.value;
                    screens.dispatchEvent(new Event('change'));
                    const images = [...document.querySelectorAll('figure img')];
                    await Promise.all(images.map(im => im.decode()));
                    const [native,after,ref] = images;
                    if(images.length!==3 || images.some(im=>!im.naturalWidth))
                        throw Error(option.value+' missing image');
                    const [w,h]=document.querySelector('#size').value.split('x').map(Number);
                    if(option.value==='mini'){
                        if(after.naturalWidth!==400 || after.naturalHeight!==160) throw Error('Mini geometry');
                    } else if([native,after].some(im=>im.naturalWidth!==w || im.naturalHeight!==(option.value==='transport'?72:h))) throw Error('Unexpected native size '+option.value);
                    checked+=3;
                }
                return checked;
            })()""")
            print(mode, size, result, "image panels decoded", flush=True)
    print(
        "Window controls and fixture links:",
        js("""(async()=>{
        const paths=new Set();
        for(const m of document.querySelector('#mode').options)
        for(const o of document.querySelector('#fixtureSize').options){
            document.querySelector('#mode').value=m.value;document.querySelector('#fixtureSize').value=o.value;
            document.querySelector('#fixtureSize').dispatchEvent(new Event('change'));
            for(const a of document.querySelectorAll('a[href^="fixtures/"]'))paths.add(a.href)
        }
        for(const src of paths){const img=new Image();img.src=src;await img.decode()}
        return paths.size
    })()"""),
    )
finally:
    close_tab(tab)
