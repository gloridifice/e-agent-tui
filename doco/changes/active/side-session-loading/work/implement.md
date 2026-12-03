# Implementation

## Baseline and goals

The workspace runner previously delayed split creation until the Pi worker reached readiness. Keep the existing snapshot and binding path while exposing the new pane during startup.

## Overall approach

`SessionWorkspace` reserves a creation and opens its visible slot immediately. The workspace runner owns pending creation and cancellation, including the source session identity and background launch handle. Populate the already open conversation from the qualified worker without replacing its frontend state. A Pi fork chooser stays bound to the source slot. Its private RPC title identifies the preparation operation and is replaced before display. Cancellation resolves only that chooser, including one arriving after its preparation was retired.

## APIs and data model

The side slot has a frontend state and composer before it owns a local lease or native worker. `SideStartup` owns the background job and source identity until the worker qualifies. The existing queue owns captured prompts.

## Algorithms and rules

Use the existing local prompt queue for ordinary sends, captured as after-turn entries until the startup command port connects. Initial attachment must preserve these entries. Startup failures leave the pane editable and the queue undelivered; do not switch to the detached first-send path. Preserve the existing native snapshot, workspace, and staged-artifact lifecycle.

## Fixed decisions and discretion

No new runtime support, default fork semantics, or automatic startup retry. Only an untouched composer receives fork prefill. Acquisition and spawn scheduling may change as long as typing and focus remain responsive.

## Verification and documentation impact

Update the parallel conversation interaction and presentation contracts and localized help. Verify the phased startup with the existing build and focused checks, plus a terminal smoke check where the fixture or configured Pi runtime permits it.
