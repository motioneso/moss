# Email package

## 0.5.7

- Email settings use the shared settings rows: labels on the left, controls on the right.

## 0.5.6

- The screens follow the theme and the light or dark mode chosen in Settings.

## 0.5.5

- Add the `countCachedMessages` public API so Connectors can tell a person how many saved emails go with a connection they remove, without reading Email's tables.

## 0.5.4

- Add `email-understand` on-arrival job and `enqueueUnderstand` public API (24-hour window, daily cap, `alertedAt` watermark).
- Raise newly understood important mail in the owner's Main chat with phone/desktop chat notifications and no bell items, marking Main chat provenance as holding outside mail content.
- Add `GET`/`PUT /alert-settings` and Email settings controls for chat alerts and quiet hours.

## 0.5.3

- Give the Email guest a bounded fuel allowance for collecting proactive signals. Initializing its text scrubbers exhausted the default allowance and left the email scan in `EmailCallFailed`.

## 0.5.2

- `collectMonitorSignals` can read the clock, so the proactive scan can collect email signals on a real install.
- Secret scrubbing for signal text uses the old patterns: links in brackets or capitals, bearer values across any white space, a password on the line after its label, and CR, U+2028 and U+2029 line ends.

## 0.5.1

- Required modules are installed automatically after owner setup on a fresh native installation.

## 0.5.0

- Add public calls `getBriefingSource` and `setBriefingSource` so Briefings can read and change the signed-in person's Include in briefings switch. They share storage with the Email settings screen and touch only the caller's own preference.

## 0.1.0

- Add the Email package: the cached mail messages of the signed-in person (and messages shared with them), and the Email settings.
- Read and write the same table and preferences as the original server, with the same defaults when a choice was never saved.
- Add the Settings, Email screen for briefings, task capture mode and drafted replies.
- Add a public interface so Connectors can add and update cached messages.
- Sync, sending mail and reading mail with a model are not included. This package never contacts a mail service.
