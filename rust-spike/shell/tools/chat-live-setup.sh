#!/usr/bin/env bash
# Sourced by the live Chat launchers before any build or server startup.
: "${CARGO_TARGET_DIR:?Set task-owned CARGO_TARGET_DIR}"
export CHAT_SAVED_DIST="${CHAT_SAVED_DIST:-$CARGO_TARGET_DIR/dist}"
python3 rust-spike/shell/tools/chat-live-setup.py \
  --server "${CHAT_SAVED_SERVER:-$CHAT_SAVED_DIST/moss-server}" --web "$CHAT_SAVED_DIST/web"
mkdir -p "$CARGO_TARGET_DIR"
if [[ -z "${CHAT_SAVED_OUT:-}" ]]; then
  CHAT_SAVED_OUT=$(mktemp -d "$CARGO_TARGET_DIR/chat-live.XXXXXX")
  export CHAT_SAVED_OUT
fi
export CHAT_SAVED_RUNNER_BASE="${CHAT_SAVED_RUNNER_BASE:-$CHAT_SAVED_OUT/runners}"
mkdir -p "$CHAT_SAVED_OUT" "$CHAT_SAVED_RUNNER_BASE"
