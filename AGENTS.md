# Patina Player: agent rules

Read `roadmap.md` first. For any UI work also read `design/DESIGN.md` and match `design/master.html`. Your task names a roadmap item; its Definition of done and Proof method are your contract.

## Layout
- `crates/pp-*`: Rust libraries (no Tauri dependency). `app/src-tauri`: Tauri 2 shell. `app/src`: SvelteKit (static) + TypeScript UI.
- `research/`: Symfonium research. `research/symfonium-styles/` and `research/symfonium/` are third-party/local only and git-ignored. Never commit them or copy them into tracked fixtures.

## Rules
- No `unsafe` in our code (`unsafe_code = "forbid"` workspace lint). Do not relax it.
- Rust owns network, database, audio, colour maths and style conversion. The UI renders state and sends intents.
- No new Tauri plugins or capabilities without saying why in your final report. Keep the CSP strict; no remote scripts, fonts or images.
- No colour literals in UI code outside the theme token layer.
- Never contact Trevor's real music server. Use the local Navidrome container (`dev/navidrome/`).
- Linux only. Fedora 45 is the dev machine; WebKitGTK 4.1.
- Never run `rm -rf` (or any recursive delete) on a directory you did not create in this task, and never on a runtime/session directory (XDG_RUNTIME_DIR, private D-Bus/compositor dirs): the document portal and other FUSE mounts there point at Trevor's real files. Unmount (`fusermount -u`) and delete only named files you created. Never delete anything outside your worktree.
- Stay inside the files/crates your task owns. Other agents work in parallel in other worktrees.
- Commit each working slice on your branch with a clear message. Do not push.
- Finish with: what was done, proof (commands + output excerpts, screenshot paths), and anything not done.

## Checks
- `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
- `cd app && pnpm check && pnpm build`
