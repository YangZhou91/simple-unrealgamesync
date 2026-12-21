# P4/Git functional mock gate

Functional tests execute the actual Rust P4Executor and GitService using a
strict synthetic CLI program. Test manifests describe exact command arguments,
working directory, invocation order, stdout, stderr, exit code and optional
blocking state. The helper rejects unexpected calls, never invokes another
CLI, and is only built when the functional-test feature is requested. Each
test creates a disposable synthetic root. Ordinary production builds retain
default p4/git executable selection.

```bash
npm run test:mock
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
npm test -- --maxWorkers=2
npm run build
```

Test matrix: P4 connectivity, unsafe scope fail-closed, workspace isolation,
target CL/exclusions, sync byte estimate, rollback errors, edit-not-changed,
audit offline and unmapped, cancellation; Git status, stash/pull/pop sequence,
failed pull restoration, failed or ambiguous stash stops pull, conflict,
preexisting stash retention, and cancellation/lock release; fixture rejects
unexpected commands. These mocks are the fast functional gate; a real scratch
P4/Git integration is still needed for CLI-version behavior, and native
desktop package smoke is separate.

Windows and Debian CI workflow candidates are nonpublishing. No real P4
server, remote Git repository or UE is involved in the mock test.

## Native Windows acceptance (Phase 5)

On CS04 Windows, source commit `7619e15a7b133bdbb48084d178b34cb9a85fe236`
passed 498 frontend tests, 306 Rust tests and 16 scripted CLI tests. The
new dry-run test catches the actual failure found in an installed build:
P4 exits nonzero; the old code returned a zero count and misreported the
workspace as current. A failed/timed-out count is now unknown; stale successful
results are invalidated, and the panel and sidebar show failure/unverified.

Installation and upgrade test used separate current-user product identity,
executable name, data profile and temporary path. The old release source
`bf8c83e3d244cfb4e71951996f161fccedb6ee37` was installed with test version
1.9.0 then upgraded to the Phase 5 candidate using test version 1.9.1.
The workspace JSON and fixture bytes remained identical; settings (threads 2,
interval 17) were intact in the reopened window. Test version 1.9.2 built from
the fix was installed, then the actual offline state was checked in the native
WebView2 window (P4 unavailable, sync status unknown). The isolated product
was uninstalled; production configuration and installed program untouched.
The labels 1.9.1/1.9.2 are **test-only**, not public releases.

To reproduce: build via the documented `npm run tauri -- build --debug --ci
--no-sign --bundles nsis,msi --config src-tauri/tauri.ci-nonpublishing.conf.json`
command. Do not install the production identifier over a developer's existing
profile. Desktop smoke used separate identity and loopback-only P4/update
endpoint, no production server. Both Windows candidate packages were rebuilt
unsigned, SHA-256 verified; NSIS install/upgrade tested in isolated identity.
MSI compilation was verified, not a separate MSI installation test. The
production Windows automatic update configuration remains unchanged; Linux
continues to use manual package updates. No release was published.

### Workspace missing-file recovery
An incremental Perforce sync compares requested revisions to the server have
list, not the presence of files on disk. With exclusions configured, sync
scopes are discovered from the server's mapped immediate directories and
literal files (including directories absent on disk), not directory listings.
A successful incremental sync is followed by a missing-only preview and, when
needed, `p4 clean -d -I` on the same included scopes, followed by verification.
This restores the exact have revision after the requested sync (not necessarily
HEAD). It never runs unrestricted clean or blanket force sync; P4 retains
opened files, existing local modifications and untracked files during this
recovery step. Excluded paths are not repaired. The periodic behind count is
still a revision-lag estimate, not a full local integrity audit; execute a sync
to recover missing files. Permissions, cancellation and recovery failures must
not masquerade as successful completion.

The native disposable P4D test now erases an included source directory and
root project file while retaining their have revisions, tests an excluded
missing file and an opened edit, and verifies historical bytes and an
idempotent repeat. The dependency mock gate checks exact scope and recovery
command ordering and incomplete recovery failure.

**Opened files:** pre-release regression also detects missing local bytes in included pending edits/adds without reverting them. Pending deletion and move/delete are intentionally absent and are excluded from this check. Lost unshelved edits require user review; the base revision cannot restore unsubmitted content.

### Git status and process failure regression

The Git service no longer accepts cached revision counts when its fetch fails,
or accepts missing/malformed revision-count output as a verified current
workspace. The functional gate simulates a failed fetch followed by a
successful status refresh, invalid revision-reference output, and synthetic
process spawn/wait failures after the operation creates a stash. The
process-failure fixtures verify restoration of the operation's stash when the
pull process is confirmed stopped, and explicit failure if restoration fails.
If the process state cannot be confirmed, preserve the stash and warn instead
of attempting restoration while the process may still be writing.

A separate functional test executes a disposable synthetic project generator
after a successful mock Git pull; it exits nonzero and must emit a
`genProject` failure rather than full success. This verifies the distinction
between the Git checkout update and the complete update-and-generate workflow.
It does not execute UnrealBuildTool. The 30-second helper timeout for stash,
status, and restore operations is unchanged pending production diagnostics.
