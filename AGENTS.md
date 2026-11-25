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

This machine's disk and memory are nearly full (Trevor, 2026-11-25). Binding:
- **One cargo build at a time, machine-wide, with 4 jobs.** Never run `cargo` directly: use `just quick <crate>`, `just check`, `just bundle`, `just release`, or `just cargo <args>` for anything else; they all wait on one shared lock. `.cargo/config.toml` sets `jobs = 4` (CARGO_BUILD_JOBS=4).
- **Clean up when your task is finished:** delete your worktree's `target/` (`rm -rf /absolute/path/to/worktree/target`), stop any daemons or browsers you started, and say so in your report; Benchy then removes the worktree.
- Keep the number of release builds per task to one, at the end.

Further guidance:
- Inner loop: `just quick <crate>` (one crate's clippy + tests). Never build the whole workspace while iterating.
- UI work: `just ui` and open `http://localhost:1420/?mock` (mock data, no Rust build). Use the real Tauri window only for the final proof.
- Headless proofs use debug builds unless the thing being proven is speed or memory.
- Run `just check` (machine-wide lock, one at a time) and at most one release build per task, at the end.
- Timing and memory numbers are only valid when `uptime` load is below 8; record the load next to every number.

- `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
- `cd app && pnpm check && pnpm build`
