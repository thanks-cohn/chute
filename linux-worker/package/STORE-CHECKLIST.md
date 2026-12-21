# Chrome Web Store and Garuda acceptance

Record each line as PASS, FAIL, or NOT_RUN with the observation, Chrome version, package
version, Wayland or X11 session, and Worker artifact SHA-256. Use a disposable basket and
non-personal fixtures. This checklist accompanies the automated suite.

1. Install Chute normally from Chrome Web Store. In `chrome://extensions`, confirm ID
   `hpcpnigfadojjmnbflfhkfkallfafajb`. Record package version and manifest version from
   the installed package. Record SHA-256 for manifest.json and all installed JS files from
   the Chrome profile's Extensions directory. Compare the scripts to the August baseline.
2. With Chute running, open its popup, shelf and floating bin. Check empty basket, badge,
   uploads and clear. Drop the same name twice and verify two entries with distinct IDs.
   Import a local file, a webpage image via right-click, a link, and selected Unicode text.
3. Verify image thumbnail and original bytes. Clear the basket, open history, recall an item
   and check the original hash after download. Repeat after closing and reopening Chrome.
4. Use two normal HTTPS pages with a file input. Attach on each using the extension, then
   drag to the input. Record any Local Network Access prompt and the result with normal
   browser defaults. Also drag to a file manager using a disposable destination and verify
   the downloaded bytes. Record clipboard and file behavior under Wayland and X11.
5. In extension DevTools Network, record whether privileged GET requests send the exact
   extension Origin. An originless request is rejected by this candidate. Record request
   method, route category, Origin and browser status only. Omit file IDs and private data.
6. On the disposable basket, opt in to service restart, logout/login, sleep/wake, and reboot
   individually. Check status, retained bytes and reliability after each. Check upgrade and
   reinstall, then uninstall. Verify that originals, history and reliability remain.
7. With a consenting separate local user, verify that the second user cannot read the
   first user's health or file routes and sees a fixed-port conflict if starting a Worker.
