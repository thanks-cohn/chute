# Baseline and published package

The sole historical source is `thanks-cohn/chute@4c6a9a89620a7de63a0331bbd7f1f5bf403b5d3a`
(`windows-chrome-store`, 2026-08-22). The starting beta branch added the mandate
to that tree. Work on the candidate uses the beta branch and a detached reference
worktree that serves isolated fixtures. November sources are excluded.

The owner supplied Chrome Web Store ID `hpcpnigfadojjmnbflfhkfkallfafajb`. It is
the production allowlist entry's extension ID, yielding
`chrome-extension://hpcpnigfadojjmnbflfhkfkallfafajb`. The pinned source manifest
reports MV3, extension version 2.2.0 and minimum Chrome 114. It declares HTTP
loopback permissions. The store builder adds icons and rewrites the manifest
formatting. The actual installed package's version, hashes and network behavior
are pending owner-local collection. Chrome Web Store access returned a proxy
error here. The bundled Chromium's SUID sandbox helper also prevented launching
the browser in this execution context.

The baseline hashes below are SHA-256 of files in the Git tree.

| Path under `extension/` | SHA-256 |
| --- | --- |
| manifest.json | b8eb232b093955a802b234127f3c08db19b820d946662902b380afecd1427747 |
| background.js | b599f256c7efb7a9e72795c4c7d9c91c03d9eae889c39a20891bb8fa2621bdd8 |
| bin.js | 65b6aaa4623281c9f82552de514dbe41033bcdffa2548143e54dc892f450614c |
| bin-capture-settings.js | b605193d1a06043f076c0f17c665a1d12337b76f115a6efb6b91b1e7fe883562 |
| bin-drag-support.js | 08be4d11bb5b3de13c91e80cd959f095c2c0a04b28a30f332ed6f6cd61c72312 |
| bridge-fixes.js | 91b457ffee338321c3fb576adccf8325380d363a3f90a9d932131c2cf1dacc22 |
| content.js | 3341455deaa1ccd6090797929c6d8ca82063c8e59f8dccf2c0dfb47f593c49cc |
| drag-relay.js | 45a65afa2c3aad3b591c0074b0f70a0cdaf63c3d9afd126e948cf62df8f21738 |
| popup.js | 0448ee11531b67ef1f3154c3e2b56ffe63f1bdf5d08f9db2f5c1cc211b350307 |
| shelf.js | 0c68b68861e5181f8cfe107a79a07513d6b6e60d66b03475ad4ec2a7421f3b92 |

| August source | Linux implementation |
| --- | --- |
| `extension/background.js`, `popup.html`, `shelf.html`, `bin.html` and their scripts | Fixed-port Axum route dispatch in `linux-worker/src/api.rs` |
| `content.js`, `drag-relay.js`, `shelf.js` and `background.js::attachFile` | Read-by-ID API and `media::response` |
| `src/chute/server.py` | `api::dispatch`, `api::upload`, `media::response` |
| `src/chute/store.py`, `HISTORY_FORMAT.md` | `store.rs` and `migrate.rs` |
| `src/chute/cli.py`, `windows_app.py`, `scripts/install-user.sh` | `main.rs` and the Linux-only package scripts |

`shelf.js` also runs inside the popup, while `bin.js` lives in the web-accessible
extension iframe. `bridge-fixes.js` is present in the tree and isn't referenced
by these August HTML entrypoints or the manifest. Its alternate attach and
thumbnail calls informed discovery. Drag scripts pass an ID and public filename
and MIME in the transfer. Image, text and link imports go through uploads.
The reference CLI ZIP/send workflow is outside this candidate's CLI command set.

See [test reproduction](TESTING.md), [observable API](CONTRACT.md) and the
[installed-package checklist](../../linux-worker/package/STORE-CHECKLIST.md).
