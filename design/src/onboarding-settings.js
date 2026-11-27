/* Pinned onboarding and settings states, using the product's component markup. */
function specimenSwitch(key, label, help, layout = 'settings', badge = '') {
  const id = `spec-${key}`;
  const button = `<button type="button" class="pp-switch" role="switch" data-toggle="${key}" aria-checked="false"
    aria-labelledby="${id}" aria-describedby="${id}-help"></button>`;
  if (layout === 'settings') return `<div class="pp-set-row pp-set-row--switch"><span></span>
    <span><span class="pp-set-row__label" id="${id}">${label}</span><br><span class="pp-set-row__help" id="${id}-help">${help}</span></span>${button}</div>`;
  return `<div class="${layout}">${button}<span class="pp-help"><strong class="pp-label" id="${id}">${label}</strong>${badge}<br>
    <span id="${id}-help">${help}</span></span></div>`;
}

function onboardingCards() {
  const steps = ['Welcome', 'Connect', 'Library', 'Appearance'];
  const progress = (current) => `<ol class="pp-steps" aria-label="Set-up steps, ${steps[current]}">
    ${steps.map((name, i) => `<li class="pp-steps__step${i === current ? ' is-current' : i < current ? ' is-done' : ''}" ${i === current ? 'aria-current="step"' : ''}>
      <span class="pp-steps__mark" aria-hidden="true">${i < current ? icon('check') : i + 1}</span>${name}</li>`).join('')}
    </ol>`;
  const action = (label, quiet = false) => `<button type="button" class="pp-btn pp-btn--${quiet ? 'quiet' : 'primary'}" aria-disabled="true">${label}</button>`;
  const card = (i, heading, help, body, actions) => `<section class="pp-card pp-onboard" aria-labelledby="spec-ob-${i}">
    ${i > 0 ? progress(i) : ''}
    <div><h3 class="pp-card__title" id="spec-ob-${i}">${heading}</h3><p class="pp-card__lede">${help}</p></div>
    ${body}<div class="pp-form__actions">${actions}</div>
  </section>`;
  return [
    card(0, 'Welcome to Patina Player', 'Browse, search and play music from your Navidrome or Subsonic server, or from a folder on this computer.',
      '', action('Connect a server') + action('Play music from a folder', true)),
    card(1, 'Connect to your music server', 'Sign in once and Patina reconnects by itself.',
      `<div class="pp-form">
        <div class="pp-form__row"><label class="pp-label" for="spec-url">Server address</label>
          <div class="pp-field"><input id="spec-url" type="url" value="https://music.example.org"></div></div>
        <div class="pp-form__pair">
          <div class="pp-form__row"><label class="pp-label" for="spec-user">Username</label><div class="pp-field"><input id="spec-user" autocomplete="username" value="listener"></div></div>
          <div class="pp-form__row"><label class="pp-label" for="spec-pass">Password</label><div class="pp-field is-invalid"><input id="spec-pass" type="password" autocomplete="current-password" aria-invalid="true" aria-describedby="spec-pass-error"></div>
            <p class="pp-field-msg" id="spec-pass-error">${icon('triangle-alert')}The server rejected that username or password.</p></div>
        </div>
        ${specimenSwitch('plainHttp', 'Allow plain HTTP', 'Only use this on a network you trust.', 'pp-form__switch')}
      </div>`, action('Back', true) + action('Save and connect')),
    card(2, 'Syncing your library', 'Albums appear as they arrive. You can carry on while the library syncs.',
      `<div class="pp-syncbox" role="status">
        <div class="pp-progress is-waiting" role="progressbar" aria-label="Library sync" aria-valuetext="412 albums fetched so far">
          <div class="pp-progress__fill" style="--pp-fill:35%"></div></div>
        <dl class="pp-facts"><dt>Found on the server</dt><dd>500 albums so far</dd>
          <dt>Fetched this sync</dt><dd>412 albums · 4,936 tracks</dd></dl>
      </div>`, action('Skip the rest', true) + action('Continue while it syncs')),
    card(3, 'How should it look?', 'Both can be changed at any time in Settings.',
      `<div class="pp-form"><div class="pp-form__row"><span class="pp-label">Light or dark</span>
        ${opts('Light or dark', radio('themeMode', 'system-ld', 'Match the desktop', icon('monitor')) +
          radio('themeMode', 'light', 'Light', icon('sun')) + radio('themeMode', 'dark', 'Dark', icon('moon')) +
          radio('themeMode', 'black', 'Black', icon('moon', 'pp-icon--solid')))}
        </div>${specimenSwitch('followCover', 'Follow the cover', 'The window takes its colours from the track that is playing.', 'pp-form__switch')}</div>`,
      action('Back', true) + action('Open my library')),
  ].join('');
}

function settingsRows() {
  return `<div class="pp-settings pp-settings--one"><div>
    <section class="pp-set-group" aria-labelledby="spec-start"><div class="pp-set-group__head"><h3 class="pp-set-group__title" id="spec-start">Start-up</h3></div>
      ${specimenSwitch('restoreQueue', 'Pick up where you stopped', 'Put the last queue back when Patina starts, paused at the same place in the same track.')}
    </section>
    <section class="pp-set-group" aria-labelledby="spec-desktop"><div class="pp-set-group__head"><h3 class="pp-set-group__title" id="spec-desktop">Desktop</h3></div>
      ${specimenSwitch('closeToBackground', 'Keep playing when the window is closed', 'With music playing, closing the window hides it and the music carries on. Open Patina again, or use the desktop’s media controls, to bring it back. With nothing playing, closing quits.')}
    </section>
    <section class="pp-set-group" aria-labelledby="spec-cache"><div class="pp-set-group__head"><h3 class="pp-set-group__title" id="spec-cache">Cache</h3></div>
      ${row('server', '<label for="spec-cache-limit">Audio kept on disk</label>', 'The oldest audio is dropped first when the cache fills.', '',
        '<select class="pp-select" id="spec-cache-limit"><option>512 MB</option><option selected>1 GB</option><option>2 GB</option></select>')}
      <p class="pp-set-row__help pp-set-group__msg" role="status">118 MB of 1 GB audio · 8 MB in 24 covers</p>
    </section>
    <section class="pp-set-group" aria-labelledby="spec-output"><div class="pp-set-group__head"><h3 class="pp-set-group__title" id="spec-output">Output</h3></div>
      ${row('volume-2', '<label for="spec-output-device">Play through</label>', '“System default” follows whatever the desktop is set to.',
        '<div class="pp-set-row__opts"><select class="pp-select" id="spec-output-device"><option>System default</option><option>Desktop speakers — Analog Stereo</option><option>Monitor — HDMI</option></select></div>')}
    </section>
    <section class="pp-set-group" aria-labelledby="spec-music-folders">
      <div class="pp-set-group__head"><h3 class="pp-set-group__title" id="spec-music-folders">Music folders</h3></div>
      <div class="pp-set-group__body">
        <p class="pp-help">Patina plays these folders alongside your server. New files appear by themselves.</p>
        <div class="pp-server-row">${icon('music')}<div><p class="pp-server-row__name">~/<strong>Music</strong></p>
          <p class="pp-set-row__help" role="status">Scanned 2 minutes ago · 10,000 tracks</p></div>
          <div class="pp-server-row__tools"><button class="pp-btn" aria-disabled="true">Rescan</button><button class="pp-btn pp-btn--quiet" aria-disabled="true">Remove…</button></div></div>
        <div><button class="pp-btn" aria-disabled="true">Add folder…</button></div>
        <div><button class="pp-btn pp-btn--quiet" aria-disabled="true">Enter folder path</button></div>
      </div>
    </section>
  </div></div>`;
}

function serverRows() {
  const action = (label, style = '') => `<button type="button" class="pp-btn${style ? ' pp-btn--' + style : ''}" aria-disabled="true">${label}</button>`;
  const permissions = [
    ['stars', 'Stars', 'When you favourite or unfavourite a track here, star or unstar it on the server too.'],
    ['plays', 'Plays', 'Report what you play, so the server’s play counts and scrobbling stay current.'],
    ['playlists', 'Playlists', 'Let playlists you create or change here be saved on the server.'],
    ['playQueue', 'Play queue', 'Save your queue and position on the server, so another player can pick up where you stopped.'],
  ];
  return `<div class="pp-settings pp-settings--one"><div>
    <section class="pp-set-group" aria-labelledby="spec-servers"><div class="pp-set-group__head"><h3 class="pp-set-group__title" id="spec-servers">Servers</h3>${action('Add server', 'quiet')}</div>
      <div class="pp-server-row">${icon('server')}<div style="min-inline-size:0">
        <p class="pp-server-row__name" title="Home library">Home library <span class="pp-tag">In use</span></p>
        <p class="pp-set-row__help pp-server-row__name" title="listener at https://music.example.org">listener at https://music.example.org</p>
      </div><div class="pp-server-row__tools">${action('Test connection')}${action('Edit', 'quiet')}${action('Remove…', 'quiet')}</div>
      <dl class="pp-facts"><dt>Server</dt><dd>Navidrome 0.64.2</dd><dt>Subsonic API</dt><dd>1.16.1 · OpenSubsonic</dd>
        <dt>Extensions</dt><dd><span class="pp-tags"><span class="pp-tag">transcodeOffset</span></span></dd>
        <dt>Last synced</dt><dd>Just now <button class="pp-btn pp-sync-now" aria-disabled="true">Sync now</button></dd></dl>
      <div class="pp-server-row__section" role="group" aria-labelledby="spec-writes">
        <p class="pp-label" id="spec-writes">Changes Patina may make on this server</p>
        <p class="pp-help">All off to start with. Patina only reads your library unless you allow more.</p>
        ${permissions.map(([key, label, help], i) => specimenSwitch(key, label,
          help + (i ? ' This build saves your choice for when it can send these.' : ''), 'pp-write-row',
          i ? ' <span class="pp-tag">Not sent yet</span>' : '')).join('')}
      </div></div>
      <div class="pp-server-row">${icon('server')}<div style="min-inline-size:0">
        <p class="pp-server-row__name" title="Archive of studio recordings and concert recordings">Archive of studio recordings and concert recordings</p>
        <p class="pp-set-row__help pp-server-row__name" title="listener at https://archive.example.org">listener at https://archive.example.org</p>
      </div><div class="pp-server-row__tools">${action('Use this server')}${action('Test connection')}</div></div>
    </section>
  </div></div>`;
}

/* The sidebar's server block: closed, open, renaming, and with several servers. Then diagnostics and the developer overlay. */
function serverBlock() {
  const trigger = (name, open = false) => `<button type="button" class="pp-server${open ? ' is-open' : ''}" style="inline-size:auto;max-inline-size:216px" aria-haspopup="dialog" aria-expanded="${open}" title="${name}: listener at music.example.org">
    <span class="pp-status-dot" aria-hidden="true"></span><span class="pp-server__name">${name}</span>${icon('chevron-down')}</button>`;
  const head = (name) => `<div class="pp-serverpop__head"><p class="pp-serverpop__name">${name}</p><p class="pp-serverpop__sub">listener at music.example.org</p></div>`;
  const item = (glyph, label, extra = '', attrs = '') => `<button type="button" class="pp-menu__item" ${attrs}>${icon(glyph)}<span class="pp-menu__label">${label}</span>${extra}</button>`;
  const sep = '<div class="pp-menu__sep" role="separator"></div>';
  const pop = (label, body) => `<div class="mp-spec"><p class="pp-help">${label}</p><div class="pp-menu pp-serverpop is-specimen" role="dialog" aria-label="Server, ${label}">${body}</div></div>`;
  const states = [['synced', 'check', 'Synced 24 Nov 2026, 7:55 pm', ''], ['syncing', 'refresh-cw', 'Syncing: 1,240 albums so far', ''],
    ['error', 'triangle-alert', 'The last sync stopped. See why in Server settings.', 'Last synced 23 Nov 2026, 9:02 am'],
    ['offline', 'cloud-off', 'Offline: can’t reach the server. Your library is still here.', 'Last synced 23 Nov 2026, 9:02 am'], ['never', 'info', 'Not synced yet', '']];
  const tips = `<div class="mp-spec"><p class="pp-help">The dot is the sync state; the tooltip (hover 600 ms, or keyboard focus at once) says it with an icon and words</p>
    <div class="pp-cluster" style="align-items:flex-start;gap:var(--pp-space-4)">${states.map(([kind, glyph, text, last]) => `<div style="display:grid;gap:6px;justify-items:start">
      <p class="pp-server" style="inline-size:auto"><span class="pp-status-dot pp-status-dot--${kind}" aria-hidden="true"></span><span class="pp-server__name">${kind}</span></p>
      <div class="pp-tooltip pp-servertip is-specimen" role="tooltip"><strong class="pp-servertip__line">Home library</strong><span class="pp-servertip__line">listener at music.example.org</span>
        <span class="pp-servertip__state">${icon(glyph)}<span>${text}</span></span>${last ? `<span class="pp-servertip__line">${last}</span>` : ''}</div></div>`).join('')}</div></div>`;
  return tips + `<div class="mp-spec"><p class="pp-help">Closed, hover, open, and a name too long for the sidebar</p>
      <div class="pp-cluster">${trigger('music.example.org')}${trigger('Home library', true)}${trigger('Archive of studio recordings and concert recordings')}</div>
      <p class="pp-server pp-server--none" style="inline-size:auto"><span class="pp-status-dot pp-status-dot--off" aria-hidden="true"></span><span class="pp-server__name">No server</span></p></div>
    ${pop('One server', head('music.example.org') + item('type', 'Rename…') + sep + item('settings', 'Server settings'))}
    ${pop('Renaming, in place', head('music.example.org') + `<form class="pp-serverpop__form" onsubmit="return false">
        <label class="pp-label" for="spec-rename">Name</label><div class="pp-field is-focus"><input id="spec-rename" type="text" value="Home library" maxlength="80" placeholder="music.example.org"></div>
        <p class="pp-help">Leave it empty to use music.example.org.</p>
        <div class="pp-form__actions"><button type="button" class="pp-btn pp-btn--quiet">Cancel</button><button type="submit" class="pp-btn pp-btn--primary">Save name</button></div></form>`)}
    ${pop('Several servers', head('Home library') + item('type', 'Rename…') + sep + `<p class="pp-serverpop__label">Switch server</p>`
      + item('check', 'Home library', '<span class="pp-menu__hint">In use</span>', 'aria-pressed="true"') + item('server', 'Archive of studio recordings and concert recordings', '', 'aria-pressed="false"')
      + sep + item('settings', 'Server settings'))}`;
}

function diagnosticsPage() {
  const row = (label, help, button) => `<div class="pp-set-row"><span></span><span><span class="pp-set-row__label">${label}</span><br><span class="pp-set-row__help">${help}</span></span>${button}</div>`;
  const log = [
    '2026-11-24T19:11:58.204+08:00  INFO sync: started server=Home library mode=incremental',
    '2026-11-24T19:11:58.391+08:00 DEBUG http: GET getAlbumList2 status=200 42ms u=[redacted] t=[redacted] s=[redacted]',
    '2026-11-24T19:12:04.012+08:00  INFO sync: finished in 5.8s',
    '2026-11-24T19:14:20.551+08:00  INFO player: stopped -> playing track="A very long track title that goes on well past the edge of the log box so the line scrolls sideways"',
  ].join('\n');
  return `<div class="pp-settings pp-settings--one pp-settings--wide"><div>
    <section class="pp-set-group" aria-labelledby="spec-report"><div class="pp-set-group__head"><h3 class="pp-set-group__title" id="spec-report">Report a problem</h3></div>
      ${row('Diagnostics', 'Everything on this page as text, with the last 200 log lines. Passwords, tokens and the server address are left out.', `<button type="button" class="pp-btn pp-btn--primary">${icon('copy')}Copy diagnostics</button>`)}
      ${row('Debug bundle', 'A zip of the log files and these diagnostics, redacted the same way, to attach to a bug report.', `<button type="button" class="pp-btn" aria-expanded="true">${icon('download')}Export a debug bundle…</button>`)}
      <form class="pp-form pp-set-group__msg" onsubmit="return false"><div class="pp-form__row"><label class="pp-label" for="spec-path">Save as</label>
        <div class="pp-field is-invalid"><input id="spec-path" type="text" class="pp-mono" value="/root/patina-player-debug-20261124-1912.zip" aria-invalid="true"></div>
        <p class="pp-field-msg">${icon('triangle-alert')}<span>Couldn’t save the bundle there. Permission denied (os error 13) Nothing was written; choose another place and try again.</span></p></div>
        <div class="pp-form__actions"><button type="button" class="pp-btn pp-btn--quiet">Cancel</button><button type="submit" class="pp-btn pp-btn--primary">Export</button></div></form>
    </section>
    <section class="pp-set-group" aria-labelledby="spec-about"><div class="pp-set-group__head"><h3 class="pp-set-group__title" id="spec-about">About</h3><button type="button" class="pp-btn pp-btn--quiet">${icon('refresh-cw')}Refresh</button></div>
      <div class="pp-set-group__body"><dl class="pp-facts pp-facts--report">
        <dt>Patina Player</dt><dd>0.1.0 (21d0c21)</dd><dt>WebKitGTK</dt><dd>2.50.1</dd><dt>GTK</dt><dd>3.24.51</dd>
        <dt>Server</dt><dd>Navidrome 0.64.2<span class="pp-facts__aside"> · Home library</span></dd>
        <dt>Extensions</dt><dd><span class="pp-tags"><span class="pp-tag">transcodeOffset</span><span class="pp-tag">songLyrics</span></span></dd>
        <dt>Last sync</dt><dd>Stopped 24 Nov 2026, 7:12 pm<span class="pp-report-error">${icon('triangle-alert')}<span class="pp-mono">The server’s answer did not add up: album 6zbP5qoAEa1vKtzMt5WNCx reports 14 songs and returned 13.</span></span></dd>
        <dt>Cache</dt><dd>488 MB of 1.0 GB audio · 37 MB in 412 covers</dd>
        <dt>Audio output</dt><dd>Scarlett 2i2 USB</dd><dt>Stream</dt><dd>FLAC · 44.1 kHz · 16 bit · stereo · 987 kbit/s</dd></dl></div></section>
    <section class="pp-set-group" aria-labelledby="spec-memory"><div class="pp-set-group__head"><h3 class="pp-set-group__title" id="spec-memory">Memory</h3></div>
      <div class="pp-set-group__body"><table class="pp-report-table"><thead><tr><th scope="col">Process</th><th scope="col" class="is-num">In use (PSS)</th><th scope="col" class="is-num">Resident (RSS)</th></tr></thead>
        <tbody><tr><th scope="row">patina-player <span class="pp-facts__aside">48211</span></th><td class="is-num">118 MB</td><td class="is-num">164 MB</td></tr>
        <tr><th scope="row">WebKitWebProcess <span class="pp-facts__aside">48240</span></th><td class="is-num">248 MB</td><td class="is-num">306 MB</td></tr></tbody>
        <tfoot><tr><th scope="row">Total</th><td class="is-num">366 MB</td><td></td></tr></tfoot></table></div></section>
    <section class="pp-set-group" aria-labelledby="spec-log"><div class="pp-set-group__head"><h3 class="pp-set-group__title" id="spec-log">Log</h3><button type="button" class="pp-btn pp-btn--quiet">${icon('folder-plus')}Open log folder</button></div>
      <div class="pp-set-group__body"><pre class="pp-log" tabindex="0" role="region" aria-label="Log lines">${log}</pre></div></section>
    <section class="pp-set-group" aria-labelledby="spec-logempty"><div class="pp-set-group__head"><h3 class="pp-set-group__title" id="spec-logempty">Log, empty</h3></div>
      <div class="pp-set-group__body"><p class="pp-help">No log lines yet. They appear here as the app works; Refresh reads them again.</p></div></section>
  </div></div>
  <div class="mp-spec"><p class="pp-help">Developer overlay (Ctrl+Shift+D). Inverse surface, monospace numbers, never animated.</p>
    <aside class="pp-devlay is-specimen" aria-label="Developer overlay"><div class="pp-devlay__head"><span class="pp-devlay__title">Developer</span>
      <button type="button" class="pp-devlay__btn">Reset</button><button type="button" class="pp-devlay__btn" aria-label="Hide developer overlay">${icon('x')}</button></div>
      <dl class="pp-devlay__facts"><dt>Frames</dt><dd>60 fps <span class="pp-devlay__dim">· longest 18 ms</span></dd><dt>Player events</dt><dd>5 /s</dd>
        <dt>Memory</dt><dd>366 MB PSS<br><span class="pp-devlay__dim">app 118 MB · web 248 MB</span></dd></dl>
      <table class="pp-devlay__table"><thead><tr><th scope="col">Backend call</th><th scope="col">n</th><th scope="col">p50</th><th scope="col">p95 ms</th></tr></thead>
        <tbody><tr><th scope="row">library_albums</th><td>214</td><td>3.1</td><td>11.8</td></tr><tr><th scope="row">library_search<span class="pp-devlay__bad"> 1 failed</span></th><td>36</td><td>4.0</td><td>9.2</td></tr>
        <tr><th scope="row">player_state</th><td>12</td><td>0.4</td><td>0.9</td></tr></tbody></table></aside></div>`;
}
