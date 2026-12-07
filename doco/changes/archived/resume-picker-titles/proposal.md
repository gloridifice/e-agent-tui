<!-- doco:change mode=proposal-only -->
<!-- doco:lifecycle v=1 created-at=- completed-at=2026-12-07T08:57:00Z archived-at=2026-12-07T08:57:01Z -->
# Recognizable titles in the application resume picker

## Purpose

Recent conversations in the same checkout often appear as identical `Conversation` labels with different ID prefixes. A reader should be able to recognize a conversation from what it was about.

## Scope and acceptance

In the interactive application picker, show an existing descriptive title, otherwise an excerpt from the first user message, including for conversations created before this change. An empty conversation without a descriptive title shows a localized unnamed label and short ID. Show the working directory in Bark immediately to the left of the right-aligned age, leaving enough space for a recognizable title. Keep the current marker, ordering, filtering and ID-based reopen. Selecting one of two identically titled rows must still reopen the intended conversation.

Do not generate titles with a model, modify stored conversation history, or change CLI output or native session naming. Record the picker behavior in the current interaction contract.

## Result

Delivered descriptive saved titles or first-user excerpts, a localized unnamed title with short ID, and workspace text beside the age. Selection still reopens by conversation ID. The picker does not rewrite history or change the CLI listing.

## Verification

Both scoped resume rendering tests passed. Source review confirmed the title fallback and ID-based reopen. The fallback checks only the first 128 transcript records: a legacy conversation whose first user message occurs later can remain unnamed. The user explicitly accepted closure with this known gap. No product code or current interaction contract was changed during closure.
