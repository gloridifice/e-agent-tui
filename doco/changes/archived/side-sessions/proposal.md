<!-- doco:lifecycle v=1 created-at=2026-10-26T08:48:02Z completed-at=2026-12-03T04:11:04Z archived-at=2026-12-07T08:44:55Z -->
# Side sessions

## Purpose

Allow a user to continue a separate conversation alongside an existing working conversation without replacing the original runtime. Main and side are frontend roles, not backend session identities.

## Scope and acceptance

- Deliver Pi support first through provider-neutral frontend interfaces. DSH retains its existing single-session behavior and must not advertise unsupported creation operations.
- Permit one main and one side conversation. Each owns its transcript, composer draft, scroll, Preview selection, model/effort, queues, questions, approvals and runtime. Both can work concurrently in the same workspace; this does not isolate filesystem changes or create Git worktrees.
- On successful attachment, remember Preview's width/collapsed and fullscreen state and automatically collapse it. Restore that state when returning to one conversation, even after swap or main promotion. Pending or failed creation leaves Preview unchanged; temporary width changes must not overwrite the saved preference. Initially divide the available conversation area equally between main (left) and side (right). Allow dragging their divider with placeholder panes and percentages, committing on release and clamping both panes to usable widths without folding or closing either. Keep the ratio only for the current two-conversation lifetime, independent of Preview and stable across Reading, responsive resizing and role swaps; reopening side starts equally. A manually reopened Preview follows focus while retaining conversation-local selection/scroll. Mouse clicks focus a conversation; wheel scrolling does not change keyboard focus.
- Bare <code>/side</code> forks and focuses a side conversation at the latest user message without a chooser, or switches focus if a side exists. With no user message it reports an error. <code>/side clone</code>, <code>/side new</code>, and <code>/side fork</code> create and focus a side conversation; reject creation if a side conversation or creation operation already exists. Explicit fork displays a fixed snapshot of historical user entries; cancellation leaves the original layout and runtime intact.
- Side-runtime startup, clone snapshot loading, fork-choice preparation and branch creation MUST run asynchronously without blocking the current page. While creation is pending, input, scrolling, focus changes and both existing conversation/event streams remain responsive. Cancellation or stale completion MUST release candidate resources; only an initialized candidate may attach and receive focus.
- While preparing or starting a side conversation, show a right-aligned localized opening label with the existing tool spinner in the composer's bottom rule, using the Honey-equivalent running color. It takes priority over Tips, adds no row, and clears on success, failure or cancellation. Focusing an existing side does not show it.
- Clone and fork may read a safe historical snapshot while the source continues working. Never copy an active task, partial response, queue, approval, question, or composer draft. Fork restores the selected user text in the new composer; clone leaves it empty. New inherits workspace, model and reasoning effort but no history.
- <code>/side close</code> and ordinary exit commands close the focused conversation while two are open. Closing main promotes side without exiting the program. Closing a busy conversation requires confirmation and stops only that runtime. Saved history is retained. With no side, <code>/side close</code> reports that no side session is open; ordinary exit behavior is unchanged.
- <code>/side swap</code> exchanges positions and roles without backend requests or idle restrictions. Focus follows the conversation. <code>/side main</code> does not exist.
- Reject opening a side conversation when the collapsed-Preview layout leaves insufficient width for two usable composers. If an already-open split becomes too narrow, retain both runtimes and display the focused conversation until sufficient width returns.
- No new or modified tests without separate user authorization. Validate using compilation, scoped existing checks and isolated manual runtime exercises. Update help and current contracts as behavior is delivered, not before.

## Non-goals

More than two conversations, DSH side-runtime implementation, automatic session deletion, workspace isolation, new persistent frontend session formats, changes to native standalone <code>/fork</code> and <code>/clone</code>, and automatic completion or archival of this change.

## Result

Delivered independently owned Pi side sessions with responsive preparation, clone/fork/new creation, focus and role switching, and transient Preview and split layout. Windows terminal exercises with disposable Pi sessions verified creation and cancellation, asynchronous startup, draft isolation, and divider and Preview restoration. Scoped builds and checks passed. DSH remains single-session; hosted-provider and general terminal parity were not exercised.
