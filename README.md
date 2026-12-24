# Chute — Installation

> **PROPRIETARY — ALL RIGHTS RESERVED.** The original Chute/Chutey source and current repository materials are **not licensed for public use, including personal, educational, or noncommercial use**. Installation, execution, copying, modification, redistribution, or other use requires prior express written authorization from the applicable rights holder, except where a valid earlier grant, applicable law, GitHub's applicable terms, or a third-party license provides independent rights. **The installation instructions below are for rights holders and previously or expressly authorized users only; they do not grant permission.** See [LICENSE](LICENSE).


## Official Windows Build

**[Download Chute for Windows — Official Windows Release 1](https://github.com/thanks-cohn/chute/releases/tag/windows-consolidation-rc1)**

This is the current recommended Windows companion build. The owner successfully upgraded from the previous Windows installation and confirmed that Release 1 works with the published Chrome Web Store extension. A first-time customer installation, reboot persistence, and extended reliability testing are still pending.

1. Install or keep the [Chute Chrome Web Store extension](https://chromewebstore.google.com/detail/chute/hpcpnigfadojjmnbflfhkfkallfafajb).
2. Download [Chute-Setup.exe](https://github.com/thanks-cohn/chute/releases/download/windows-consolidation-rc1/Chute-Setup.exe) and compare its SHA-256 against [SHA256SUMS](https://github.com/thanks-cohn/chute/releases/download/windows-consolidation-rc1/SHA256SUMS).
3. Run the installer and open Chute in your browser.

The official release page includes the installer, checksum, and build information. The original November 17, 2026 installer is preserved as the [archived rollback build](https://github.com/thanks-cohn/chute/releases/tag/chutey-playback-starter-33-day-working-verified-2026-12-20); it is not the recommended download.

For development, you can load this repository's `extension/` folder using Chrome's Developer mode. Compatibility with the current development extension is not independently confirmed for this specific Windows build.

---

# Chute

**Drag it in. Drag it back out.**

**Meet Chutey, our mascot.** Think of him as a little basket between your **desktop and your browser**: just drag and drop things into him, then drag them back out when you need them.

Drop a file, image, link, or bit of text into Chutey. When you're ready, drag it back out wherever you need it.

That is the whole idea.

Instead of repeatedly opening file pickers, digging through Downloads, copying things to the desktop, or uploading the same image again and again, you get one temporary place to put things while you work.

```text
Desktop ──┐
          ├──> Chute ───> ChatGPT
Browser ──┤             ├──> Google image search
          │             ├──> Yandex image search
          │             ├──> upload boxes
          │             └──> another browser
          └──<────────────── drag it back out
```

## Why Chute exists

The desktop has drag and drop. The browser has drag and drop. Somehow, moving things **between the two** can still feel more awkward than it should.

You find an image in one place, save it, remember where it went, open another site, click Upload, browse back to the file, select it, and repeat.

Chute turns that into:

1. Drag it into Chute.
2. Go where you want it.
3. Drag it back out.

It is especially useful when you are moving the same handful of files and images through several websites, search engines, chats, browsers, or workspaces during one session.

## What can I do with it?

- **Desktop → browser:** drop a file from your computer into Chute, then drag it into a website later.
- **Browser → browser:** collect an image, link, or selection from one page and use it somewhere else without hunting for it again.
- **Browser → search:** drag an image from Chute into supported image-search flows.
- **Browser → ChatGPT:** drag a Chute file or image back into ChatGPT's drop area.
- **Browser → another Chromium browser:** Chrome, Edge, Brave, Opera, and other supported Chromium browsers can use the same local basket on the same computer.
- **Keep something nearby:** remove items from the live basket without immediately losing them. Chute keeps local history so preserved items can be recalled.

## Supported web destinations

As of **August 2026**, Chute has special compatibility handling for:

- **ChatGPT** for file and image drop workflows
- **Google** image search / Google Lens flows
- **Yandex** image search flows

Normal upload areas on many other websites can work too. The sites above are the ones Chute currently goes out of its way to support when ordinary browser drag-and-drop behavior is not enough.

## What makes Chute different?

Chute is not trying to become a cloud drive, a file manager, or a giant productivity suite.

It is trying to make one very common action feel obvious:

> **I have this thing here. I want it over there.**

### One Chutey for the browser

You do not need a separate temporary folder for every browser window. Chutey gives supported Chromium browsers on the same computer one shared place to hand things off.

### Real files come back out

Chute is not just a list of filenames or copied links. When you preserve a file or image, you can drag the actual item back into supported destinations.

### It remembers what you removed

Chutey can stay uncluttered without losing what you've kept. Preserved items move into local history and can be recalled later.

### It stays local

Chute does not require a cloud account just to keep things in Chutey. The companion keeps Chute's working files and history on your own computer.

### It can get out of the way

The floating Chute can remain visible, auto-hide near the edge of the screen, or be replaced by right-click access if you prefer a quieter browser.

### It can preserve images intelligently

For browser images, Chute can keep the full original and, if you want, create a separate custom-size copy. Small interface thumbnails are only for recognition and never replace the real file.

### It is designed to recover, not strand you

On Windows, Chute can start with your computer and wake its companion again when the browser needs it. If Chute has gone to sleep, the current extension is designed to ask the native helper to wake or relaunch the local companion and reconnect automatically. If automatic recovery fails, Chute offers **Reconnect** instead of expecting you to understand local servers or port numbers.

## How Chute compares

Chute overlaps with several useful tools, but its target is a little different.

| Tool | What it is great at | Where Chute is different |
| --- | --- | --- |
| [Dropover](https://dropoverapp.com/) | A polished macOS drag-and-drop shelf with file actions and sharing tools | Chute is centered on the handoff between Chromium browsers and the local computer, including web drop targets such as ChatGPT and image search |
| [LocalSend](https://localsend.org/) | Sending files between nearby computers and phones over the local network | Chute is mainly about moving things around **one computer** while you browse, rather than choosing another device and transferring to it |
| AirDrop / Quick Share | Fast device-to-device transfer | Chute is a temporary browser/desktop basket, not a nearby-device transfer system |
| Clipboard managers | Keeping copied text and images handy | Chute is built around files, drag targets, browser images, links, and drag-back-out workflows rather than only copy/paste |
| Google Drive / Dropbox / OneDrive | Long-term storage, syncing, and sharing | Chute is for immediate handoff. There is no need to upload something to a cloud folder just because you want to use it on another webpage |

The closest mental model is probably a **drag-and-drop shelf for the browser**, but Chute is deliberately narrower than a full file utility. Its job is to shorten the distance between finding something and using it somewhere else.

## A few everyday examples

### Search an image you found online

You find an image on a webpage and want to reverse-search it.

**Without Chute:** save image → find Downloads → open image search → choose upload → find the file again.

**With Chute:** drag image into Chute → open Google or Yandex → drag image out.

### Move a desktop file into ChatGPT later

You have a PDF, image, or document on your desktop, but you are not ready to use it yet.

Drop it into Chute. Keep browsing. When you reach ChatGPT, drag it back out into the conversation.

### Work across browsers

You found something in Chrome but need it in an Opera or Edge workflow.

Put it in Chute once. Open the other browser. Take it back out.

## Chute + FrameChute

Chute also works well with [FrameChute](https://github.com/thanks-cohn/framechute), a persistent spatial workspace.

A simple way to think about the pair is:

**Chute catches things. FrameChute arranges them.**

Chute handles the quick handoff. FrameChute is where you can move, resize, layer, save, and return to material later.

> **FrameChute compatibility note:** The Chute version currently published in the Chrome Web Store may not support dragging Chute images directly into FrameChute. The **current fixed Chute extension in this GitHub repository does**, including with the **Chrome Web Store version of FrameChute**. If you specifically want Chute → FrameChute image dragging, use the current GitHub Chute extension until the Store build catches up.

Neither requires the other.

## Install

### Windows

Use **[Chute — Official Windows Release 1](https://github.com/thanks-cohn/chute/releases/tag/windows-consolidation-rc1)** for the current Windows companion.

1. Install or keep the [Chute Chrome Web Store extension](https://chromewebstore.google.com/detail/chute/hpcpnigfadojjmnbflfhkfkallfafajb).
2. Download [Chute-Setup.exe](https://github.com/thanks-cohn/chute/releases/download/windows-consolidation-rc1/Chute-Setup.exe), verify its SHA-256 against [SHA256SUMS](https://github.com/thanks-cohn/chute/releases/download/windows-consolidation-rc1/SHA256SUMS), then run the installer.
3. Open Chute in your browser.

The companion provides local storage for the files you choose to drop into Chute. The companion keeps the files you choose to drop into Chutey on your own computer.

### Linux

Linux currently uses the repository installer.

```bash
sh install.sh
```

The installer sets up Chute locally and prints the `extension/` folder to load in your Chromium browser.

Then open your browser's Extensions page, enable **Developer mode**, choose **Load unpacked**, and select that `extension/` folder.

## Privacy in one sentence

**Your Chute basket is local to your computer unless you deliberately drag or upload something into another service yourself.**

Read the full [Chutey Privacy Policy](https://chutey.world/privacy) on the official website. A historical copy remains in [`PRIVACY.md`](PRIVACY.md) during the website/application repository separation.

## License

Chute/Chutey is **proprietary and All Rights Reserved** under the [Chute Proprietary Source License 2.0](LICENSE). No general permission is granted to install, run, copy, modify, share, or otherwise use the covered original source or current builds for **any purpose**, including noncommercial or educational purposes, without prior express written authorization from the applicable rights holder(s), except where independently permitted by law, earlier valid grants, applicable GitHub terms, or third-party licenses.

**Previous grants are not retroactively revoked.** Earlier snapshots distributed under the Chute Source-Available Non-Commercial License v1.0 or any other valid terms retain their lawful existing rights. Public source visibility is not a new license.
