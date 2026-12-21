# Almighty Chutey — development headquarters
2026-12-21 | Owner direction and proposed roadmap; not a claim of implemented features.

## Product tracks
- Chute: existing free Store extension, unchanged stable channel.
- Developer Beta: free unpacked experimental package, independent versions, advanced CSS, mascot animations, themes, shelf customization and reduced motion. Investigate official manifest public key to preserve Store ID hpcpnigfadojjmnbflfhkfkallfafajb; verify both Workers and do not weaken origin restrictions.
- Almighty Chutey: proposed $7 one-time desktop companion, independent of Chrome, floating bottom-right mascot, shared basket/history with browser via compatible native Worker. Research Tauri/Rust, Windows and Linux (Wayland/X11 separately).

## Feature backlog and milestones
1. Beta packaging and compatibility; keep stable releases unchanged.
2. Visual laboratory: CSS, expressions, animations, themes, size/position, lightweight mode.
3. Quick Drag: direct drag from mascot retrieves last file, whole folder, last batch, entire basket, pinned collection, ZIP or asks user; configurable modifiers, copy default, move only when verified, history retention, conflict handling, storage location/limits and cleanup.
4. Folder intelligence: recursive ingest and export, preserve hierarchy and bytes, individual retrieval, reference vs snapshot modes, detect missing/changed sources, safe symlinks, report inaccessible files, explicit ZIP fallback where destinations reject directories.
5. MP4: ingest manually deposited files, drag in/out, lazy thumbnails, duration/resolution, optional playback, no transcoding by default.
6. Large files: disk-backed references/streaming, bounded memory, progress/cancel, integrity, recovery where supported, no unnecessary copies; qualify 100 MB, 1 GB, 5 GB, 20 GB, 50 GB, 100 GB, concurrent transfers. Targets not verified.
7. Cloud infrastructure: Google Drive, Dropbox, OneDrive, Cloudflare R2, Amazon S3, Google Cloud Storage, Azure Blob, Backblaze B2, DigitalOcean Spaces, Wasabi. Test files/folders/batches, limits, integrity and native vs API-assisted compatibility. Google/Yandex/ChatGPT also qualify. Optional ReDown coordination, independent products and authorized APIs.
8. Desktop independence: floating mascot and shelf survive browser closure, tray, startup, Explorer/Linux file manager, right-click, clipboard, native drag-out into editors/email/browser; shared Worker with authorized clients. No silent data loss or security relaxation.
9. Benchmark original Python, Linux Rust and Windows Workers: startup, idle/peak RAM, CPU, throughput, concurrency, thumbnails, recovery, MTBF/MTTR; diagnostics export.
10. Commercial qualification: clean install, upgrade, reboot, uninstall, extended use, signing/store requirements. Website, GitHub, Microsoft Store, Flathub, AUR candidates.

## Known references
- Windows candidate bf56c9a734bfbab8c9ed4b0de673569efb389d65; owner reported successful upgrade and Store extension use; extended qualification pending.
- Linux reliability 8de322a; Btrfs fix feeb3e9.
- Existing branches to audit (existence verified, contents not yet consolidated): experimental/chutey-desktop-sdk, premium-v2, linux-v2.5-desktop-overlay, chute-framechute-integration, development-2026-11-03, feature/filechute-style-shelf-ingest, direct-drop-google-yandex, feat/chutey-faces-gallery-2026-11-10, linux-worker-rust-beta.
- Stable Store source branch windows-chrome-store; preserve.
- Windows release branch release/windows-rc-bf56c9a; preserve.

## Next action
Inventory all historical proposals, docs and experimental implementations across branches. Record exact source paths and commits, deduplicate into this directory, classify implemented/proposed/obsolete, preserve originals and conflicting decisions. Do not merge experimental code or change releases during documentation consolidation. Maintain this README as canonical index; split detailed specifications into adjacent Markdown files as needed.

Feed him anything. Take it anywhere.
