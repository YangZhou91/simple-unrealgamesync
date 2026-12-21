# Windows / Debian candidate packages

Windows base config is unchanged: NSIS/MSI and signed release updater.
Debian 13 amd64 preview uses the platform-specific .deb configuration and
manual package updates. Install native Tauri build dependencies first (GTK3,
WebKitGTK 4.1, Ayatana appindicator, librsvg, build-essential and pkg-config).

```bash
npm ci
npm run test:mock
npm run tauri -- build --debug --bundles deb --ci --no-sign
```

The unsigned debug candidate is not a release. Verify dpkg-deb metadata and
SHA-256, extract for inspection, and use a proper Debian graphical desktop
for actual installed smoke. Windows unsigned manual package candidate uses
tauri.ci-nonpublishing.conf.json to disable signing/updater artifact output.
CI workflows are local candidates, not executed remotely. Actual Windows
and installed graphical acceptance must be verified independently.

## Recovered Debian candidate evidence
Debug candidate built from source commit `65d79f99e370df2bd178f63727967fb96b026cdd`.
Version 1.9.0, amd64, 15,074,284 bytes.
SHA-256: `097587fb1880d921db7c2f8e64a5c46e31007c05b1721c398af2c03bcf1aa66b`.
Package control/contents, desktop entry, extracted x86-64 ELF, and shared libraries verified. This is an unsigned debug candidate, not a production release. Cloud graphical startup not accepted (local display service unavailable); Windows machines offline. Current source-level gates: native Mock 15/15, Rust 309/309, frontend 494/494, real scratch P4 1/1.

## Phase 5 repaired same-source candidate (supersedes previous binaries)

Runtime/source commit: `7619e15a7b133bdbb48084d178b34cb9a85fe236`.

| Unsigned Debug package | Bytes | SHA-256 |
|---|---:|---|
| Windows x64 NSIS | 6018715 | `5b237dd92c7aaed4ce8fa2adfa376a45d5fbbb6ae0fc4e50e96c3331603b1eb8` |
| Windows x64 MSI | 9703424 | `8da7a5b025d976400f7e11b6248023cb9d810eef32bb65df721e73623d745740` |
| Debian 13 amd64 .deb | 15067946 | `0f0bb6d37f995e699d96214e09fb8c65a9c5930f1887245fc4ecef5a9328bf57` |

Debian package control fields: simple-unreal-game-sync / 1.9.0 / amd64,
Depends libayatana-appindicator3-1, libwebkit2gtk-4.1-0, libgtk-3-0.
Extracted ELF is x86-64 and every linked library resolved. Native Rust 309/309,
frontend 498/498 (serial, extended timeout due to cloud contention), mock 16/16; real P4D integration passed against newly prepared scratch depot
(fully isolated HOME, P4 environment and no production servers). Native P4D
no-op sync -n produced up-to-date warnings and exit 0. An initial integration
run with inherited environment failed at fixture edit; isolated fresh fixture
rerun passed. Xvfb with private Xauthority and TCP disabled could not establish
local Unix listeners, even in a separately permitted execution. Debian desktop
installation, actual WebKit GUI and reboot/persistence remain **unverified**;
package extraction and dependency checks do not replace those tests.

See docs/functional-testing.md for Windows installed/upgrade smoke and the
actual offline misreport repro/fix. Test packages use a separate identity;
production installer upgrade is not implied. No signing, remote CI, or release.
