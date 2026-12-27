//! Start a drawer or queued voice turn, including owner-scoped attachment resolution.
use super::*;
impl RunnerShellData {
    fn resolve_attachments(
        &self,
        ids: &[String],
    ) -> Result<Vec<moss_chat_attachments::Meta>, ChatError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let Some((store, access)) = &self.inner.attachments else {
            return Err(ChatError::Refused("Attachments are unavailable."));
        };
        store
            .resolve(access, ids)
            .map_err(|_| ChatError::Refused("Attachment not found. Please re-attach the file."))
    }
    pub(super) fn start_turn(
        &self,
        message: &SendMessage,
        turn_id: String,
        begin: Begin<'_>,
    ) -> Result<Start, ChatError> {
        let mut message = message.clone();
        safety_core::diag::step("chat", "turn-requested");
        {
            let mut st = self.inner.state.lock().expect("chat lock");
            if st.turn.is_some() {
                safety_core::diag::fail("chat", "turn-refused", "another turn is still running");
                return match begin {
                    Begin::Drawer | Begin::DrawerSteer(_) => Err(ChatError::Busy),
                    Begin::Queued(_, _) => Ok(Start::Deferred),
                    Begin::Voice(request, _) => {
                        st.waiting.insert(request.id);
                        Ok(Start::Deferred)
                    }
                };
            }
            if message.fresh_conversation {
                st.book.clear();
                st.completed.clear();
            }
            // The turn is claimed before saving, so two sends cannot both start. Saving takes
            // a database round trip, so it runs with the claim held but not the lock's contents.
            let title = derive_job_title(&message.text);
            st.turn = Some(OpenTurn::new(turn_id.clone(), title, self.inner.limits));
        }
        let release = |agent_unsure: bool| {
            let mut st = self.inner.state.lock().expect("chat lock");
            st.turn = None;
            if agent_unsure {
                st.agent_thread = None;
            }
            self.inner.turn_done.notify_all();
        };
        let attachments = match self.resolve_attachments(&message.attachment_ids) {
            Ok(metas) => metas,
            Err(error) => {
                release(false);
                return Err(error);
            }
        };
        if message.text.trim().is_empty() && attachments.is_empty() {
            release(false);
            safety_core::diag::fail(
                "chat",
                "turn-refused",
                "the message and attachments were empty",
            );
            return Err(ChatError::Refused("Write a message or attach a file."));
        }
        let thread = match self.inner.store.current() {
            Ok(thread) => thread,
            Err(e) => {
                eprintln!("moss-server: could not open the conversation: {e}");
                safety_core::diag::fail(
                    "chat",
                    "turn-failed",
                    "the conversation could not be opened",
                );
                release(false);
                return Err(ChatError::Unavailable);
            }
        };
        // Guard queued turns before recall/rollover/replay: the queued message must belong to the
        // conversation currently on screen (mirroring Begin::Voice), and still exist.
        if let Begin::Queued(queued_thread, message_id) = begin {
            if thread != queued_thread {
                release(false);
                return Ok(Start::Deferred);
            }
            match self.inner.store.load_queued_message(message_id) {
                Ok(Some((loaded_thread, _))) if loaded_thread == queued_thread => {}
                Ok(_) => {
                    release(false);
                    return Ok(Start::Unclaimed);
                }
                Err(_) => {
                    release(false);
                    return Err(ChatError::Unavailable);
                }
            }
        }
        // The agent has not seen this conversation (first turn since a restart, or after a
        // switch), so it gets the saved summary and turns first, as the old app replays them.
        // This runs before the question is saved, so the question is never part of the replay.
        // The unsaved store has one conversation (nil id) and never resets.
        let question = message.text.clone();
        // Only user text is defused. A generated manifest from saved history must survive.
        message.text = crate::chat_instructions::neutralize_framing(
            &moss_chat_attachments::neutralize_framing(&message.text),
        );
        if let Begin::DrawerSteer(ref prefix) = begin {
            message.text = format!("{prefix}\n\n{}", message.text);
        }
        // Memory is recalled for every message from the person's own words. A failed search
        // leaves the message without memory; it never blocks the turn.
        let recall = match self.inner.store.recall_for_turn(&question) {
            Ok(found) => found,
            Err(e) => {
                eprintln!("moss-server: could not recall memory for this message: {e}");
                Default::default()
            }
        };
        let (unseen, session_due) = {
            let st = self.inner.state.lock().expect("chat lock");
            let unseen = !thread.is_nil() && st.agent_thread != Some(thread);
            let due = !unseen
                && !thread.is_nil()
                && st.agent_turns >= 1
                && st.agent_tokens + crate::chat_replay::estimate_tokens(&question)
                    > SESSION_BUDGET_TOKENS;
            (unseen, due)
        };
        let mut relaunched = unseen;
        if session_due {
            // A long session hands off to a fresh one once a summary makes that fit. Until then
            // the healthy session keeps serving and a summary is requested.
            match self.inner.store.rollover(thread) {
                Ok(Some(block)) => {
                    message.fresh_conversation = true;
                    message.text = format!("{block}\n\n{}", message.text);
                    relaunched = true;
                    let mut st = self.inner.state.lock().expect("chat lock");
                    st.book.clear();
                    st.completed.clear();
                }
                Ok(None) => {}
                Err(e) => eprintln!("moss-server: could not check the agent session size: {e}"),
            }
        }
        if unseen {
            message.fresh_conversation = true;
            match self.inner.store.replay(thread) {
                Ok(Replay::Block(block)) => message.text = format!("{block}\n\n{}", message.text),
                Ok(Replay::Nothing) => {}
                Ok(Replay::Refused(why)) => {
                    release(true);
                    if matches!(begin, Begin::Queued(..)) {
                        // Keep the message visible in the queue so it is never silently lost, and
                        // return Unclaimed so the background job stops retrying until a summary or
                        // later turn lands.
                        return Ok(Start::Unclaimed);
                    }
                    // Nothing was saved or sent, so the person can ask again once it is condensed.
                    return Err(ChatError::Refused(why));
                }
                Err(e) => {
                    eprintln!("moss-server: could not replay saved chat: {e}");
                    safety_core::diag::fail(
                        "chat",
                        "turn-failed",
                        "the saved chat could not be replayed",
                    );
                    release(true);
                    return Err(ChatError::Unavailable);
                }
            }
        }
        if recall.count > 0 {
            // A passage from a chat with no provenance record may hold outside content.
            if recall.unknown_history && !thread.is_nil() {
                self.inner.provenance.mark_outside(
                    thread,
                    crate::chat_provenance::OutsideSource::RecalledMemory,
                );
            }
            message.text = format!("{}\n\n{}", recall.text, message.text);
            let noun = if recall.count == 1 {
                "memory"
            } else {
                "memories"
            };
            if let Some(open) = self.inner.state.lock().expect("chat lock").turn.as_mut() {
                open.live
                    .push_done(&format!("Recalled {} {noun}", recall.count));
            }
        }
        if let Begin::Voice(request, _) = begin {
            // Main must be what the drawer shows. Anything else leaves the request waiting.
            if thread != request.thread {
                release(false);
                return Ok(Start::Deferred);
            }
        }
        if matches!(begin, Begin::Voice(..)) && !self.inner.runner_ready() {
            // A runner that is down leaves the request queued, so the job offers it again.
            release(false);
            return Err(ChatError::Unavailable);
        }
        let begun = match begin {
            Begin::Drawer | Begin::DrawerSteer(_) => self.inner.store.begin_attached(
                &question,
                &turn_id,
                &attachments.iter().map(|m| m.display()).collect::<Vec<_>>(),
            ),
            Begin::Queued(queued_thread, message_id) => {
                match self
                    .inner
                    .store
                    .promote_queued_message(message_id, &turn_id)
                {
                    Ok(Some((promoted_thread, _))) if promoted_thread == queued_thread => {
                        Ok(promoted_thread)
                    }
                    Ok(_) => {
                        release(false);
                        return Ok(Start::Unclaimed);
                    }
                    Err(e) => Err(e),
                }
            }
            Begin::Voice(request, boot) => match self.inner.store.begin_voice_turn(request, boot) {
                Ok(VoiceBegin::Started(thread)) => Ok(thread),
                Ok(VoiceBegin::Unclaimed) => {
                    release(false);
                    return Ok(Start::Unclaimed);
                }
                Ok(VoiceBegin::Deferred) => {
                    release(false);
                    return Ok(Start::Deferred);
                }
                Err(e) => Err(e),
            },
        };
        let thread = match begun {
            Ok(thread) => thread,
            Err(e) => {
                eprintln!("moss-server: could not save the message: {e}");
                safety_core::diag::fail("chat", "turn-failed", "the message could not be saved");
                release(false);
                return Err(ChatError::Unavailable);
            }
        };
        // A refused save must leave the upload unsent so lazy cleanup can reclaim it.
        if let Some((store, access)) = &self.inner.attachments {
            if !attachments.is_empty() && store.mark_sent(access, &attachments).is_err() {
                release(false);
                return Err(ChatError::Unavailable);
            }
        }
        {
            let mut st = self.inner.state.lock().expect("chat lock");
            if let Some(open) = st.turn.as_mut() {
                open.thread = thread;
            }
            st.agent_thread = Some(thread);
            if relaunched {
                st.agent_tokens = crate::chat_replay::estimate_tokens(&message.text);
                st.agent_turns = 1;
            } else {
                st.agent_tokens += crate::chat_replay::estimate_tokens(&question)
                    + crate::chat_replay::estimate_tokens(&recall.text);
                st.agent_turns += 1;
            }
        }
        let manifest = moss_chat_attachments::manifest(&attachments);
        if !manifest.is_empty() {
            message.text.push_str("\n\n");
            message.text.push_str(&manifest);
        }
        let inner = self.inner.clone();
        let quote = question.clone();
        std::thread::spawn(move || {
            let mut report = TurnReport {
                started: Some(Instant::now()),
                ..Default::default()
            };
            safety_core::diag::step("chat", "turn-started");
            let result = inner.run_turn(&message, &turn_id, &mut report);
            if result.is_err() {
                safety_core::diag::fail(
                    "chat",
                    "turn-failed",
                    "the agent turn ended with an error",
                );
            } else {
                safety_core::diag::step("chat", "turn-finished");
            }
            inner.finish_turn(&turn_id, result, &quote, report);
        });
        Ok(Start::Started)
    }
}

#[cfg(test)]
#[path = "runner_start_tests.rs"]
mod tests;
