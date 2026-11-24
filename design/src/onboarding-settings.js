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
    ${progress(i)}
    <div><h3 class="pp-card__title" id="spec-ob-${i}">${heading}</h3><p class="pp-card__lede">${help}</p></div>
    ${body}<div class="pp-form__actions">${actions}</div>
  </section>`;
  return [
    card(0, 'Welcome to Patina Player', 'A desktop player for the music on your Navidrome or other Subsonic server.',
      `<ul class="pp-onboard__points" role="list">
        <li>${icon('server')}<span>Your library stays on your server. Patina keeps a local index so browsing and search are instant.</span></li>
        <li>${icon('check')}<span>Nothing on the server is changed unless you turn that on later, in Settings.</span></li>
        <li>${icon('palette')}<span>The window takes its colours from the cover that is playing.</span></li>
      </ul>`, action('Connect a server')),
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
