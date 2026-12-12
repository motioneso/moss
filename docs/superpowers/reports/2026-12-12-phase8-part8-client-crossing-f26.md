# Phase 8 part 8: installed-client composer diagnosis (F26)

Task JS-583, following [F22](2026-12-12-phase8-part8-client-crossing-f22.md) and
[F24](2026-12-12-phase8-part8-client-crossing-f24.md).

## Cause established before changing the driver

The diagnostic pair stayed running after the failure. The published old app was installed
and launched in standalone mode, using a generated account in an independent copy of the
synthetic server fixture. The real `/api/ai/capability-route/chat` response was HTTP 200
with `available: false`, `reason: "needs-config"` and `model: null`.

The open drawer first contains a disabled textarea during its chat recheck. When the
no-model answer arrives, it replaces the empty input with “Connect a provider”. The drawer
remains mounted, the route stays `/today`, and no page error or worker-controller change
accompanies the replacement. This is the intended no-provider state, not a drawer-close
or reload bug. The fixture account never configured a chat model.

Evidence retained in task-owned scratch includes the cropped drawer screenshot, DOM dump,
console/navigation/mutation events and `cause-control.json`. The unchanged F24
`fillSavedDraft` helper fails on this actual installed app with `locator.fill: Timeout
5000ms exceeded`: its trace resolves the disabled input, waits for it to become editable,
then records its detachment. A bounded reopen leaves the same open drawer and no textarea.

A fast fill can win the race: the first instrumented fill saved a real browser draft before
the query completed, and the nonempty draft kept its textarea after “Not connected” appeared.
That explains why increasing waits or reopening sometimes appeared to help. It does not
prepare an account with a usable model.

Current main source agrees: `useChatRoute` rechecks on opening; `Composer` replaces an empty
input when `noModelAvailable && !hasUnsentContent`. The existing host drawer suite passes
8 tests, including the no-model replacement and started-draft preservation cases. Worktree
React tests needed the existing web and UI workspace dependencies linked as well as root
dependencies; the first two dependency-resolution attempts ran no tests.

## Crossing result

Pending the single clean crossing run. No crossing pass is claimed by this diagnostic checkpoint.
