# Security model

The listener is IPv4 loopback on the fixed extension port. Check both the
literal peer address and the peer socket UID using the matching Linux kernel
socket tuple in `/proc/net/tcp` or the IPv4-mapped TCP6 entry. A missing or
ambiguous peer is rejected. The Worker self-tests ownership lookup during
startup. This separates direct traffic from distinct local Linux users on a
kernel exposing the ownership table. The port is shared across users, so
a second user gets a bind conflict. Network namespace and proxy behavior
and a real second-user test remain pending. A same-UID proxy or program,
root, or another program controlling the desktop session can act as the user.

The HTTP Host check limits unexpected targets. The exact production extension
Origin gates every basket listing, history, mutation and thumbnail read.
Origin provides a browser boundary. It does not authenticate a same-UID
native client. Public original bytes use opaque v4 IDs as capabilities,
with no public discovery endpoint. The ID must be treated as private.
A webpage shown the ID can read the original. A content script can deliver
the recipient website those bytes by design. The Worker sets sandbox CSP and
nosniff on file bytes and forces downloads for active or unknown MIME types.
No browser features are disabled as part of installation.

There is no credentialed CORS. Origins requesting privileged routes need the
Store identity even when preflighting. Webpage reads receive CORS only on the
original GET/HEAD route. Modern Chrome prompts and missing Origin on the actual
extension still require real browser verification. Failure of those gates
blocks a compatibility claim and public release.

Validated IDs and dates are parsed before use. Originals use fixed basenames
and thumbnail paths are independent. Private paths have filesystem ownership
checks and no-follow opens. Archives or imports never read untrusted absolute
legacy names. One writer holds the basket lock. A crash may leave an
inaccessible preserved file. Documented quotas and disk reservations limit
pressure from supported transfers; same-user applications can still consume
the remaining disk space. No automatic history deletion occurs.

Build dependencies are locked and notices ship in the archive. Runtime
diagnostics and monitor reports omit personal filenames, URLs, home paths,
secret values and kernel boot IDs. Storage exports are owner-controlled
data backups and contain original bytes and legacy source metadata. See
[AUDIT.md](AUDIT.md) for evidence and open gates.
