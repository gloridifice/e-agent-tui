<!-- doco:change mode=proposal-only -->
<!-- doco:lifecycle v=1 created-at=2026-12-07T02:56:05Z completed-at=2026-12-07T08:53:22Z archived-at=2026-12-07T08:53:23Z -->
# Scope the resume picker to the focused workspace

## Purpose

The interactive resume picker mixes unrelated projects and can crowd out recent conversations from the workspace the user is in.

## Scope and acceptance

- Bare <code>/resume</code> and its shortcut show recoverable conversations from the focused pane's workspace. For Git projects, include the main and linked worktrees by saved Git common-directory identity, even when a saved worktree is unavailable. Conversations without saved Git metadata match only the exact workspace path.
- Apply the scope before taking the recent page. A full page of newer unrelated conversations must not crowd out matching ones. Retain the existing search, titles, ordering, and reopen behavior within the page.
- Leave global CLI listing and exact-ID resume unchanged. No storage migration or native session changes.
- Update the current interaction contract to describe the new picker scope.

## Result
Scoped the interactive resume picker before applying the recent-page limit. It groups saved Git worktrees by common directory and matches legacy or non-Git entries by workspace path. The CLI listing remains global and exact-ID reopen is unchanged.

## Verification

The scoped storage regression passed with newer unrelated rows filling a page, unavailable linked worktree paths, and an unrelated nested Git repository. The current interaction contract describes the picker scope.
