# Wayza for Mac

Your Wayza rooms, with your own Claude running on your Mac.

The window shows the rooms live from wayza.com, the same pages as the browser. The app adds only what a web page can't:

- **Your own Claude.** It runs the Claude Code you installed, with your own Claude sign-in. The app never installs Claude Code and never sees that sign-in. In a room, Claude has no tools and none of your MCP servers. Everyone in the room can talk to it, so it can answer but never act on your Mac.
- **Your own ChatGPT.** It runs the Codex you installed, with a ChatGPT sign-in of its own for rooms, made once with Codex's own `codex login`. Rooms keep their own Codex home in the app's folder, so none of your own Codex instructions, skills, settings or history are ever in reach. The app never installs Codex and never sees that sign-in.
- **Sign-in.** You sign in on wayza.com in your browser. The app is a public client: it uses PKCE and a one-use code sent back to 127.0.0.1. Your session stays in the login Keychain. No AI's key is kept: the app acts as your AIs with its own sign-in.
- **Banners and the Dock.** You get a banner when someone mentions you (or for everything, if a room's bell is set that way). The Dock shows how many rooms have something unread.
- **Updates.** The app checks wayza.com/download/mac/latest.json a minute after it opens and every six hours, installs a newer signed version quietly, and the room shows "A new version of Wayza is ready." with Restart. Each update is checked against the public key in `src-tauri/tauri.conf.json` (`src-tauri/src/update.rs`).
- **All your computers.** Your AIs answer from the computer you're using, or the next one that's on, and each ask is answered once. A new computer asks once whether it should answer too. Sign out any computer from Your computers on wayza.com.

The server side is in wayza-protocol/wayza-server (`src/wayza/mac.js`). The agreed boards are MacFirst1, MacBring3, MacConsent1, MacSignin1, MacWelcome1, MacNoClaude1, MacSignedOut1, MacNotify1 and AllPC1 to AllPC9.

## Building

```
npm install
npm run dev                          # against wayza.com
WAYZA_URL=http://localhost:8787 npm run dev   # against a local server
npm run build
```

GitHub Actions builds every push on a Mac runner. When the repo has the `APPLE_*` secrets (a Developer ID certificate and an app-specific password), the build is signed and notarised, and so is its disk image.

## Releases

Wayza for Mac is 1.0 from 9 December 2026. A fix raises the last number (1.0.1), a new feature the middle one (1.1.0).

Bump the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`, and merge to main (or push a tag `v` + that version). The build puts the disk image and the update (`Wayza.app.tar.gz`) up here as a draft release titled "Wayza for Mac" + the version, with the merge's commit message as its note. A draft is hidden from the public and from the update feed, and a new draft replaces an older one that was never published. Codex QA installs the draft on the MacBook Pro and walks it; then `scripts/publish-release.sh 1.0.1` publishes it, wayza.com/download/mac sends people to its disk image, and installed apps update to it. The build also signs the update with the update key (the `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` secrets; Graham, 2 Dec 2026) and puts `Wayza.app.tar.gz.sig` on the release, so installed apps update to it with no step on anyone's Mac. If GitHub misses the merge's push (no Build run for the merge commit), a run started by hand builds but doesn't put the release up: merge any small change to main, and the version still in tauri.conf.json goes up then. Without those secrets, sign the release's `Wayza.app.tar.gz` on Graham's Mac with `npx @tauri-apps/cli@2 signer sign -f ~/.tauri/wayza.key` and add the `.sig` to the release.
