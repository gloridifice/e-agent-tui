# Implementation

## Baseline and goals

The baseline is the current e-agent feature checkout, including local changes to binding switching, task delivery, and side startup.

## Overall approach

The conversation lease owns workspace persistence; the Git resolver stays in e-agent. The TUI emits an owned application command. The existing lazy attachment and cwd-qualified native continuation paths handle the next send.

## APIs and data model

Store main worktree and common directory in nullable conversation columns, with the current execution directory remaining authoritative. Store a task's resolved execution directory before spawning it; its project is owned by the parent conversation. Older task rows report unknown workspace.

## Algorithms and rules

Discover metadata for legacy conversations only when their saved path is still identifiable. Update the execution directory and the previous path together under the lease. Both bridge transports and the manual command use the same validation, including the compatibility path option.

## Fixed decisions and discretion

Reuse existing idle and delivery checks before detaching. A pending result targets the source binding and cannot be transferred by this change.

## Verification and documentation impact

Validate with a scoped build and a disposable Git repository using the production Git and command paths. Update only current contracts that changed. Do not add automated tests in this phase.
