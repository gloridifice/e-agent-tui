<!-- doco:change mode=proposal-only -->
<!-- doco:lifecycle v=1 created-at=2026-11-23T08:48:35Z completed-at=2026-12-07T08:52:32Z archived-at=2026-12-07T08:52:34Z -->
# btw-questions

## Purpose
Ask about the focused conversation without steering, interrupting or waiting for its current task.

## Scope and acceptance
- <code>/btw &lt;message&gt;</code> asks a one-shot, tool-free question using the selected Pi model and effort and the current branch’s completed model context, including compaction summaries. No queued prompt, partial reply or unanswered tool call belongs to that snapshot.
- Show the question and its answer together in the message pane marked `[BTW]`. Do not open a pane, move focus, append native session entries or persist a side history. Subsequent side questions must not see earlier exchanges.
- Keep delivery independent of main agent/queue state and scoped to the originating conversation. Unsupported backends and unavailable contexts must reject locally rather than forwarding a prompt.

## Result
Delivered Pi-only <code>/btw</code> exchanges marked `[BTW]`, using the focused session's model and effort with a fresh, finalized branch snapshot and no tools. Results are conversation-local and do not become saved transcript entries or context for later side questions.

Verification: Node syntax validation and an isolated probe of the production companion with the installed Pi SDK and a local model stub passed. The probe checked model and effort, supplied branch context and completed tool results, tool removal, independent questions, wrong-session rejection, and shutdown suppression. Frontend routing and display were verified by source inspection; no live model turn ran.
