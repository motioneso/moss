# Agent file confinement on Windows and macOS

Status: design, not built. Task JS-537. Nothing here is claimed as protection until a test
shows it failing with the protection removed.

## Problem

All accounts in one Moss install share one OS user. On Linux each account's agent is confined
to its own folders. On Windows and macOS it is not, so any account's agent can read other
accounts' folders, `runner.secret`, the gateway lease and the server's data.
`confine::status()` reports `enforced: false` on both
(`rust-spike/agents/src/confine.rs`).

## How Linux does it (reference)

- `runner.rs` `launch_spec` builds a `Confinement` per launch: read-only system folders
  (`SYSTEM_READ`), the agent and gateway program folders, and write access only to the account's
  sign-in home, work, agent-home and run folders (`runner.rs` near line 307).
- `Confinement::wrap` rewrites the launch so `moss-confine` runs first (`confine.rs`).
- `moss-confine` applies a Landlock allow list to itself, then `exec`s the agent
  (`src/bin/moss-confine.rs`). Children inherit the rules. It fails closed: if the kernel
  refuses, the agent never starts.
- The environment is built from nothing and `TMPDIR` is private per account.
- Known gaps (phase 3 report): the session bus and process list are not confined, so the key
  store is reachable by a confined agent on Linux (file access is refused, the bus is not).

## Requirements for any port

1. Agent reads only: system folders, its own program folders, its own account folders.
2. Agent writes only its own account folders.
3. Agent cannot read `runner.secret`, other accounts' folders, the gateway lease of another
   account, or the server data folder.
4. Agent can still reach its own tool gateway.
5. Fail closed: if the mechanism cannot be applied, the agent does not start.
6. Child processes inherit it.

## Windows options

| Option                                 | Protection                                                                                                                                                                                | Cost                                                                                                                                                                                                                                                                                                                                                                                                                               | Verdict                                                                           |
| -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| A. Per-account low-rights Windows user | Real file isolation through NTFS ACLs. Process runs as a user that has no rights to other folders.                                                                                        | Needs an admin step to create users, a stored password per user, a profile per user, and `CreateProcessWithLogonW`/`LogonUser`. The runner (a standard user) cannot create users itself, so the installer or a helper service running as SYSTEM must. Passwords are Moss-managed secrets.                                                                                                                                          | Strong but heavy. Breaks "standard user installs" unless a service helper exists. |
| B. AppContainer plus folder ACLs       | A per-account AppContainer SID. Folder ACLs grant that SID access only to its own folders. Denied everywhere else by default. No admin needed to create it (`CreateAppContainerProfile`). | The runner sets ACLs on the account's folders (it owns them) and launches with `PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES`. AppContainers cannot use loopback by default, so the runner-to-gateway and server transport must move to named pipes (ACL'd to the SID) or a loopback exemption must be set (`CheckNetIsolation`, needs admin). Agent programs that need network (model calls) need the `internetClient` capability. | Recommended. Matches the earlier plan in `confine.rs`.                            |
| C. Restricted token or Job object only | Job objects limit process behaviour, not file reads. Restricted tokens with restricting SIDs can deny files but are fragile with child processes.                                         | Small.                                                                                                                                                                                                                                                                                                                                                                                                                             | Not enough alone. Do not ship as "confinement".                                   |

Recommended: B. Build order:

1. Named-pipe transport for runner and gateway (replaces the loopback TCP that the 6k work
   added, on Windows only). Pipe security descriptors name the account's AppContainer SID. This
   also removes the loopback port that any local user can reach.
2. `moss-confine` Windows implementation: create or open the account's AppContainer profile,
   set ACLs on the account's folders and grant read on the agent and gateway program folders, launch the agent with the security-capabilities attribute and a
   kill-on-close job object.
3. `status()` reports `enforced: true` only after a self-probe: a probe process launched inside
   the container tries to read a file in another account's folder and must be refused.

Test that must fail with the protection removed: from a Windows VM, as a standard user, launch a
probe through `moss-confine` for account alice and have it read bob's folder and
`runner.secret`. Expected: access denied. The same probe launched without the container
(control) must succeed. This needs a Windows VM; it cannot run on Linux.

Why not built here: step 1 changes the transport that 6k just landed and proved, and step 2
cannot be tested without a Windows VM run with real ACL checks. Shipping it untested would
claim protection that has not been shown.

## macOS options

| Option                                          | Protection                                                                          | Cost                                                                                                                                                                                                    | Verdict       |
| ----------------------------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| A. Seatbelt (`sandbox-exec`) profile per launch | Allow-list of file reads and writes, inherited by children. Same shape as Landlock. | Small to medium. `sandbox-exec` is deprecated but still present and used by many tools. The profile is generated from the same `Confinement` struct. Unix sockets keep working, so no transport change. | Recommended.  |
| B. Per-account macOS user                       | Real isolation.                                                                     | Needs admin to create users, a Moss-managed password, and a login-session story.                                                                                                                        | Heavy.        |
| C. App Sandbox entitlements                     | Applies to the whole app, not per agent.                                            | Cannot separate accounts.                                                                                                                                                                               | Not suitable. |

Recommended: A. `moss-confine` on macOS builds a profile from `read` and `write`, then runs
`sandbox-exec -p <profile> -- <program>` (or calls `sandbox_init`). Test: on a Mac, probe
reading another account's folder must be refused, the control must succeed. Needs a Mac run
(`MAC-RUN-SHEET.md`).

## Not covered by either

- The Linux gap for the key store has a Windows/macOS equivalent (credential stores reachable
  by the same user). Containers on both reduce it; a key store that does not share the user's
  session is a separate item.
- Process listing and window-system access are not confined.

## Open decisions for the owner

1. Windows: approve option B and the named-pipe transport move.
2. macOS: approve Seatbelt despite `sandbox-exec` deprecation.
3. Order: macOS (smaller, no transport change) first or Windows first.
