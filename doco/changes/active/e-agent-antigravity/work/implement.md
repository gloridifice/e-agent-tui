# Implementation design

## 1. Baseline and goals

No Antigravity crate exists at baseline. Read multi-agent-sessions sections 5-8 and cross-agent-subagents section 6 plus current native/interaction contracts. m3code ACP and Antigravity source is useful evidence but not a substitute for official ACP/native version contracts. Check agy availability/version without sign-in changes or model work.

## 2. Overall approach

Own crates/e-antigravity and this change's work docs. Implement native DTO/transport, lifecycle conversion and capability/history adapters. Build private protocol code in parallel; e-runtime binding and eagent registration depend on foundation handoff. Do not introduce a generic ACP framework crate for one adapter or depend on e-codex merely to reuse framing.

## 3. APIs and data model

Negotiate ACP initialize and expose actual server capabilities. Model sessions with native session ID, active prompt operation, outstanding permission requests and observed background work. Normalize messages, thoughts for live display only, plans and tools into e-runtime events. Native reasoning must not enter automatic historical exports.

Use supported session new/load/resume operations rather than guessing equivalence. Normalize available models/modes with exact native option identity. Permission responses retain the original request and actual native decision scope. Client file/terminal requests are only advertised if implemented safely; otherwise leave capabilities false and fail unexpected requests explicitly.

## 4. Algorithms and rules

One owned stdio process per runtime; bounded framing/channels, separate stderr, finite handshake/request/close deadlines and independent shutdown. Reject invalid JSON/UTF-8/oversized records. A returned prompt does not prove detached work has settled. Track observed background work; unknown settlement remains uncertain and blocks switches, rather than marking a task complete.

Cancel waits for the native completion authority. Do not implement steering by cancel-and-restart: that may kill native children and change task semantics. Version-gate steering and resumed context. Keep authentication-required outcomes safe and native-owned. Do not read credential databases.

History export must use a supported bounded source; record unavailability rather than claim full snapshots. MCP/host delegation is optional capability until per-session configuration and callback authority are qualified. Native child observation may be batch-only; do not manufacture child IDs, individual cancel/wait or success from idle batches. Application-owned Antigravity children are ordinary ACP sessions with separate application task ownership.

## 5. Fixed decisions and discretion

Fixed: official agy acp, no IDE automation/reverse-engineered endpoint/client spoofing, native authentication, no process pool, no private DB dependency for controls. DTO layout is discretionary. Record protocol evidence and unsupported native behavior before advertising it. Missing installed agy blocks runtime qualification, not independent implementation.

## 6. Verification and documentation impact

Scoped build and existing checks only. Record actual CLI/version/schema evidence versus source inference. Native paid/model calls require coordinator approval. Update delivered architecture/guides and capability contracts through integration owner, retaining clear native-control limits. Do not edit tests or mark source inspection as real runtime verification.
