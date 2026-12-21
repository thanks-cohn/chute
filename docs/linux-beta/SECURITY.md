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

The HTTP Host check limits unexpected targets, including DNS rebinding
requests carrying an external hostname. The exact production extension
Origin gates mutations and privileged preflights. Basket and history GETs
and thumbnail reads also accept requests with no Origin for parity with the
Windows companion. The Worker does not require Fetch Metadata and cannot
identify the Store extension when Origin is absent. A same-UID local program
can read that metadata, and another extension with loopback host permission
can read it if its browser sends no Origin. Applications that require
extension-specific authentication need a client handshake or another trusted
client channel.

Requests carrying an unauthorized Origin are denied on the private routes.
Origin-less responses do not grant CORS access. A website can cause an
origin-less request such as a navigation or a no-CORS load, but ordinary
website scripts are subject to the browser's same-origin policy and cannot
read the response through CORS. The loopback listener and socket UID checks
also apply. No browser features are disabled by the installer.

Public original bytes use opaque v4 IDs as capabilities, with no public
discovery endpoint. A webpage shown the ID can read the original by design.
The Worker sets sandbox CSP and nosniff on file bytes and forces downloads
for active or unknown MIME types. Webpage reads receive CORS only for
original GET/HEAD and their preflights. There is no credentialed CORS.
Local Network Access prompts and actual Store behavior on Chrome remain
part of owner verification.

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
