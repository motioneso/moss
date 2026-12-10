# Ad-hoc-signed macOS package (phase 7 part 14)

Build from `~/Jarv1s`. This is a preview installer, not a signed release. Real
Developer ID signing, hardened-runtime library validation and notarization
belong to part 17b. This package is ad-hoc signed only, so Gatekeeper will warn
on a real Mac. That warning is expected for this part.

## Layout

`Moss.app` holds a small launcher as `Contents/MacOS/Moss`. The launcher reads
`Contents/Resources/programs/current` and runs the program version named
there from `Contents/Resources/programs/versions/<version>`. A copy of the launcher also sits at
`Contents/Resources/programs/moss-launcher`, where the background service looks for it (as on Linux). That version folder is the staged release:
the app, the server, the database supervisor, the pinned PostgreSQL bundle, the
web pages and the schema. Program versions live inside the bundle apart from
user data, which stays under the user's Application Support folder. An update
can add a version beside this one and move the selector. The package itself
never moves the selector on reinstall.

Every Mach-O file in the bundle is ad-hoc signed with the hardened runtime,
libraries first, then the bundle. `codesign --verify --strict --deep` must pass.

## JIT

`moss-server` runs wasm modules through wasmtime, which writes machine code at run time. It is signed
with the `com.apple.security.cs.allow-jit` and `com.apple.security.cs.allow-unsigned-executable-memory`
entitlements (allow-jit alone still gets it killed, because wasmtime does not map code with MAP_JIT); without it macOS kills the server with
"Code Signature Invalid" while it installs the first module (found by the JS-538 parity run).

## Library validation

The phase 1 Mac proof found pgvector would not load under library validation
with ad-hoc signatures, and the macOS 26.5 parity run found `initdb` refusing
to load the bundled libpq (different Team IDs). Every program in the bundled
PostgreSQL `bin` folder therefore carries the
`disable-library-validation` entitlement. No other bundled program gets it. The gate re-signs a copy without the entitlement and records
whether pgvector still loads (a failure counts only when its output names
library validation or the code signature). On the current macOS runner it did load, so the
record there said the entitlement was not needed on that system. It stays in
place for older systems, where the phase 1 result applies.
`Contents/Resources/package.json` records this as
`library_validation_disabled_for_database_programs: true`, and the gate checks
the record against the signed bytes. Part 17 proves whether one Developer ID
team signing every library keeps library validation on.

## Translocated copies

macOS sometimes runs a quarantined app from a random `AppTranslocation` folder.
The launcher and the desktop app refuse to run from such a path. They print
`app_mac_translocated` and tell the user to move Moss to Applications and open
it again. They refuse before any data folder or database is created.

## Builds

The workflow builds on `macos-latest`. It builds the pinned PostgreSQL bundle,
builds the shell programs, stages a release, then builds the package:

```sh
python3 rust-spike/shell/tools/stage-install.py --dist DIST --postgres POSTGRES --out STAGED
python3 rust-spike/shell/macos-packages/build.py --staged STAGED --version 7.0.0 --out OUT
```

`OUT` then holds `Moss.app` and `Moss-7.0.0.dmg`. The disk image holds the same
app and an Applications link for the drag install.

## Verification

`test_macos_packages.py` exercises the release-input boundaries, the layout,
the selector and the record on any OS. `negative-controls.py` removes the stage
digest check and the path-escape check in a scratch copy and requires the
matching test to fail.

The CI job `phase7_mac_package` runs on `macos-latest`. It verifies the ad-hoc
seal, reads the library-validation record back from the signed bytes, mounts
the disk image, launches a real server program through the bundle launcher,
proves translocated copies of the launcher and the app refuse, then starts the
packaged database and loads pgvector with the pinned bundle proof. It writes
`result.json`, which records whether library validation had to be off.

Not proven by this part: real signing and notarization, the Gatekeeper
first-open dialog, a clean Mac account, the desktop window, Keychain prompts
and the macOS firewall prompt. Those belong to parts 17 and 18.
