import json, os, sqlite3, sys, time
from pathlib import Path
sys.path.insert(0, str(Path.cwd() / 'app-native/proof'))
from session import Session, ROOT
s = Session('omarchy2-' + str(os.getpid()))
out = ROOT / 'app-native/proof/omarchy2'
try:
    s.prepare()
    proc = s.start([ROOT / 'target/debug/patina-player-native'], 'initial')
    s.find('Welcome', timeout=40)
    proc.terminate(); proc.wait(timeout=15)
    db = sqlite3.connect(s.profile / 'config/player/library.sqlite')
    info = json.dumps({'ping': {'version':'1.16.1'}, 'extensions':[], 'auth_mode':'SaltedToken'})
    db.execute('INSERT INTO servers(id,address,username,info,options) VALUES(?,?,?,?,?)', ('fixture','http://127.0.0.1:1','fixture',info,'{}'))
    db.commit(); db.close()
    for detected in [False, True]:
        if detected:
            palette = s.profile / 'config/omarchy/current/theme/colors.toml'
            palette.parent.mkdir(parents=True, exist_ok=True)
            palette.write_text('mode="dark"\naccent="#a3be8c"\nbackground="#171e19"\nforeground="#e4eee2"\n')
        proc = s.start([ROOT / 'target/debug/patina-player-native'], 'detected' if detected else 'absent')
        s.find('Settings', timeout=40); s.press('Settings'); s.find('Theme mode', timeout=20)
        if detected:
            s.find('Match Omarchy theme'); s.press('Match Omarchy theme'); time.sleep(1)
        else:
            assert not any(n == 'Match Omarchy theme' for n, _, _ in s.nodes())
        time.sleep(1)
        s.capture(out / ('detected.png' if detected else 'not-detected.png'))
        proc.terminate(); proc.wait(timeout=15)
finally:
    s.close()
