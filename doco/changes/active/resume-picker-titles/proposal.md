<!-- doco:change mode=proposal-only -->
# Recognizable titles in the application resume picker

## Purpose

Recent conversations in the same checkout often appear as identical `Conversation` labels with different ID prefixes. A reader should be able to recognize a conversation from what it was about.

## Scope and acceptance

In the interactive application picker, show an existing descriptive title, otherwise an excerpt from the first user message, including for conversations created before this change. An empty conversation without a descriptive title shows a localized unnamed label and short ID. Show the working directory in Bark immediately to the left of the right-aligned age, leaving enough space for a recognizable title. Keep the current marker, ordering, filtering and ID-based reopen. Selecting one of two identically titled rows must still reopen the intended conversation.

Do not generate titles with a model, modify stored conversation history, or change CLI output or native session naming. Record the picker behavior in the current interaction contract.

## Result

Pending.
