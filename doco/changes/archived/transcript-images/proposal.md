<!-- doco:lifecycle v=1 created-at=- completed-at=2026-12-07T08:52:52Z archived-at=2026-12-07T08:52:53Z -->
# Transcript images

## Purpose

Agent Markdown image references and successful reads of image files are not visible as images in the conversation.

## Scope and acceptance

- Share the terminal's existing graphics negotiation between display math and conversation images.
- Show explicit local Markdown images in assistant replies and restore them from stored Markdown. Show successful local image reads directly below their owning tool row, with a responsive collage for grouped reads.
- Bound the entire collage to half the message width. Prepare visible images asynchronously and release hidden terminal placements without deleting source files.
- Do not ingest structured image bytes, fetch remote images, add a gallery viewer, or persist tool previews.

### Acceptance

Images preserve aspect ratio and source copy. Multiple reads have a stable, deduplicated layout. Invalid references and incompatible terminals retain text. Scroll, resize, masking and conversation changes cannot leave a stale image visible or block on file reads or codecs.

## Result

Delivered bounded local thumbnails for settled Markdown and successful live image reads, using the shared terminal-graphics capability. Image reads group under the owning tool, keep source copy intact and are not recreated from history. Scoped image and placement checks plus a Windows ConPTY fixture covered layout, resize and Markdown replay. The app built and Clippy completed with warnings. An architecture cycle check reported the same pre-existing frontend cycle on the baseline and the changed source. Physical terminal display was not verified.
