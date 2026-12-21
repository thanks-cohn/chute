# HTTP contract

The published extension uses `http://127.0.0.1:17891` and the August API speaks
HTTP/1.1. Host must be `127.0.0.1:17891` or `localhost:17891`; the listener is IPv4
loopback. Each TCP peer must have the same Linux UID as the Worker.
The authorized browser Origin is
`chrome-extension://hpcpnigfadojjmnbflfhkfkallfafajb`.

| Method and path | Request | Success | Errors |
| --- | --- | --- | --- |
| GET /health | Same-UID peer | 200 `{"ok":true,"service":"chute"}` and `X-Chute-Protocol` | 421 Host |
| GET /api/files | Authorized Origin or absent Origin | 200 `{"files":[item,...]}` | 403 Origin, 500 storage or result limit |
| GET /api/files/{id} | Opaque ID, optional Range or If-Range | 200 original bytes or 206 selected bytes | 400 malformed ID, 404 unknown ID, 416 unsatisfiable range, 500 unavailable original |
| HEAD /api/files/{id} | Same rules as GET | Metadata and length, empty body | Same as GET with empty body |
| GET /api/history | Authorized Origin or absent Origin, optional `date=YYYY-MM-DD` in UTC | 200 `{"date":null,"files":[],"previous_date":null,"next_date":null}` for empty data. Populated days return ISO dates and items | 400 invalid date or duplicate date, 403 Origin, 500 storage or result limit |
| GET or HEAD /api/thumbnails/{id} | Authorized Origin or absent Origin, optional Range | 200 or 206 WebP bytes, HEAD empty | 400 ID, 403 Origin, 404 unknown/missing, 416 range |
| POST /api/upload | Authorized Origin, raw bytes and declared length | 201 `{"file":item}` | 400 invalid or truncated input, 403 Origin, 408 body inactivity, 411 missing length, 413 size, 503 capacity, 507 storage reserve |
| POST /api/clear | Authorized Origin | 200 `{"removed":count}` | 403 Origin, 500 storage |
| POST /api/recall/{id} | Authorized Origin | 200 `{"file":item}` | 400 ID, 403 Origin, 404 missing history item, 500 original unavailable |
| POST /api/thumbnails/{id} | Authorized Origin, WebP Content-Type, length up to 256 KiB, known image target | 201 `{"ok":true}` | 400 ID, type or target, 403 Origin, 408, 411, 413, 503, 507 |
| DELETE /api/files/{id} | Authorized Origin | 200 `{"removed":true}` | 400 ID, 403 Origin, 404 `{"removed":false}` |
| OPTIONS applicable path | Authorized origin or HTTP(S) original read preflight, requested supported method | 204, no body | 400 unsupported preflight method, 403 Origin |

Items contain `id` (32 lower-case hexadecimal UUID v4), `name` (display name),
`size` (integer bytes), `mime` (string), `created_at` (UTC ISO-8601 with microseconds)
and `active` (boolean). List sorts by descending creation time with insertion
order for ties. A history day sorts by reverse insertion sequence, including
inactive originals. Days with events remain navigable even when they have no
adds. Requesting an absent day returns no files, the latest day as previous,
and null as next.

Upload takes `X-Chute-Filename` and `X-Chute-Source` as percent-encoded UTF-8.
Their defaults are `browser-file` and `browser-drop`. URL plus is literal.
The display name uses the trimmed last slash-separated component. Empty, dot
and dot-dot use the default. Filename and source have 4,096- and 8,192-byte
limits and reject controls. MIME precedence is nonempty `X-Chute-Mime`, Content-Type,
filename inference, then `application/octet-stream`. MIME must parse and fit
255 bytes. Original bytes and thumbnails occupy separate storage. Empty originals
are allowed and duplicate names produce distinct IDs. Chunked upload is outside
the contract. Response JSON uses UTF-8, `Cache-Control: no-store`, and an
`error` string for most errors. Unknown authorized paths return 404. A bad Host
returns 421 before routing. Some malformed HTTP framing is rejected by Hyper
before application handling. Storage errors use sanitized messages. After
publication and a transport failure the client can face ambiguous completion.

## CORS and media

The pinned Windows Store companion (`4c6a9a8`) served basket, history,
thumbnail and original reads without requiring Origin. Chrome 159 on Garuda
was observed omitting Origin and Referer from the toolbar popup's basket GET.
Linux accepts absent Origin on the same read paths with its existing Host and
peer checks. There is no Fetch Metadata prerequisite and no CORS grant for
absent Origin on these paths. An explicitly supplied Origin other than the
authorized Store Origin is denied on basket and history listings and
thumbnails. See [SECURITY.md](SECURITY.md) for the browser trust boundary.

Upload and thumbnail POST retain the exact Store Origin check. Clear, recall,
DELETE and privileged OPTIONS also retain this check. Their behavior is
unchanged in this candidate. The later Windows source branches contain
custom-thumbnail and provenance endpoints outside the pinned August Store
contract, and this candidate does not implement them. Browser verification of
history, thumbnails, transfers and mutation headers remains pending.

`background.js::attachFile` injects a fetch in the selected tab and
`content.js::deliverChuteFile` fetches in a content script, so an original's
opaque URL permits read-only byte access. The Worker reflects a valid HTTP(S)
web Origin for those requests and for original GET/HEAD preflights. It also
reflects the authorized extension Origin. It grants no credentialed CORS.
An originless read-by-ID can serve native browser download flows. Modern Local
Network Access prompts and site/app controls still apply. No browser flags are
needed for the intended flow.

The media response declares accurate length, original MIME, `Accept-Ranges:
bytes`, and `Content-Range` for a single closed, suffix or open range. It uses
a stable original validator derived from the immutable ID. A mismatched
If-Range yields a full response. Multiple ranges or unsatisfiable requests
return 416 with `Content-Range: bytes */size`. Headers sandbox document
interpretation, set nosniff, and use attachment disposition for potentially
active content. Filename fallback is ASCII-safe, while JSON preserves the
display name. Thumbnails use no-store so a replacement cannot reuse stale
immutable cache entries. Strict Origin/Host, explicit range/HEAD, no-store
thumbnails and the passive MIME disposition rule are intentional changes
from August.

```sh
origin=chrome-extension://hpcpnigfadojjmnbflfhkfkallfafajb
curl --noproxy '*' -sS http://127.0.0.1:17891/health
curl --noproxy '*' -sS -H "Origin: $origin" http://127.0.0.1:17891/api/files
```

Golden status/body comparison, disk effects and additional access/media tests
are documented in [TESTING.md](TESTING.md).
