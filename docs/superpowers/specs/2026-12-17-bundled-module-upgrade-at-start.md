# Built-in modules upgrade with the app (JS-715)

## Problem

A server that finished first setup never replaces an installed built-in module. An app update
that fixes a built-in module (Briefings 0.1.5, JS-710) leaves the old copy running. Every bundle
build signs with a fresh key, so a registry or file import cannot replace it either.

## Rule

At server start, for each module compiled into the app:

- The installed copy is the same module id, came from the bundle (source `moss`, no local owner)
  and no registry has ever been seen.
- The bundled version is higher than the installed version. Equal or lower does nothing.
- The bundled package passes its digest and first-party signature checks.
- Dependencies are satisfied; dependencies upgrade first.

Then the bundled copy replaces the installed one through the normal activation path (snapshot,
migration check, install and health calls, commit). The module keeps its data, settings, grants,
pin and disabled state. The installed key is re-pinned to the bundle key, for these modules only.

## Safety

- Third-party, locally signed, retained and registry-sourced modules are never touched.
- Changed SQL is refused by the existing check, so the old version keeps running.
- Any failure rolls back that module and the start continues. Failures never block startup.
- One log line per upgrade carries ids and versions only.

## Tests

`rust-spike/module-host/tests/bundled_upgrade.rs`: upgrade and key re-pin, no-op for same or older
version, refusal for local, foreign-source and post-registry installs, and a bad signature keeps
the old version.
