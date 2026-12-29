# Commitments package

## 0.1.5

- An email suggestion closes when the conversation is checked again after you reply, or when nothing is owed any more. Suggestions you accepted or rejected stay as you left them.
- Text read while the model could not be reached is read again on the next run.

## 0.1.4

- The screens follow the theme and the light or dark mode chosen in Settings.
- Suggestions on Today use the shared rows, loading and error shapes.

## 0.1.3

- Chat can reject many suggestions with one approval card. Moss is told to use that bulk tool instead of asking once per suggestion.

## 0.1.2

- Offer the Commitments chat tools with checked inputs and saved-suggestion approval cards.

## 0.1.1

- Email judgement uses the same bounded model-call window as the other model-backed package screens.

- Review saved suggestions on Today: accept, reject, or snooze until tomorrow, next week or a chosen date. Nothing is shown when there is nothing to review.
- The package includes extraction and email judgement jobs, review tools, the heartbeat source, and a reusable approval card rendered from saved records.

## 0.1.0

- Commitments starts as a built-in package. It keeps the same five tables and saved data as before.
- Listing suggestions, filtering them by status, opening one with its evidence, changing its status and marking it as not owed work through the same routes as before.
- Marking a suggestion as resolved is refused as unavailable, as before, because no checker is connected.
- A missing suggestion answers "not found" and a malformed id answers "bad request", where the old code answered with a server error.
- Finding suggestions in email and chat, chat tools, the heartbeat and the screen are not part of this package yet.
