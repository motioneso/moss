# F107: links that leave Moss work in the desktop app (JS-675)

## Result

An outside web link now opens in the user's normal browser. Before, every such link did nothing,
including "Open sign-in page" on the Claude sign-in screen.

## Cause

Both desktop web views (the welcome window and the connected-server window) refused every new
window request and blocked any navigation away from Moss, so a `target="_blank"` link went nowhere.

## Fix

New decision function `external_link::decide` in the connect shell:

| Address                                                    | Result                           |
| ---------------------------------------------------------- | -------------------------------- |
| Moss's own page (app page, or the connected server)        | stays in the window              |
| `http:` or `https:` address with a host, outside Moss      | opens in the default browser     |
| `file:`, `javascript:`, `data:`, `about:`, custom, garbage | refused (nothing happens)        |

Both web views call it from the new-window handler and the navigation handler. The opener is
`open` (macOS), `rundll32 url.dll,FileProtocolHandler` (Windows), `xdg-open` (Linux). The address
is one argument, never passed through a shell. No new crate was added. Blocked navigations still
stay blocked; they now also open outside.

## Proof

- Unit tests (4) written first. Before the fix 2 failed (outside link returned Stay, `file:` was not refused); after, all 4 pass.
- Mac (macOS 26.5.2): a scratch stand-in window with the same handler wiring and a `target="_blank"` link, clicked by script. The default browser gained a new window titled "Example Domain" (1 window to 2). The scratch copy and its build were deleted. Ben's installed Moss.app was not touched, and no Keychain prompt occurred.

## Not proven

- The real Moss.app window was not run, because the proof avoided Ben's live app and server. The handler wiring is the same code shape, not the same binary.
- The Claude sign-in button end to end on a rebuilt app.
- Windows and Linux openers (compiled paths only by reading; Linux unit tests ran).
- A page can trigger an outside open without a click. Only a server the user connected to can do that, so this is accepted.
