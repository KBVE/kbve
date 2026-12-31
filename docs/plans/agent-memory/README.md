---
audited: 2026-12-16
status: in-progress
issues: [361, 362, 363, 364, 365, 366, 367, 368, 375]
---

# agent memory — raw output stays local, what agents learn is shared

Tracked in [#361](https://gitlab.com/kbve/workspace/-/work_items/361).

Agents spend tokens twice: once reading large tool output into the context
window, and again rediscovering what an earlier session already learned. This
plan takes the ideas of [Context Mode](https://github.com/mksglu/context-mode)
and builds them on our own parts: a local context store on embeddb, and shared
notes in the `memory` schema on the KBVE server, reached through the KBVE MCP.

## Decisions

| Decision | Choice | Why |
| -------- | ------ | --- |
| Two tiers | Local store for raw output; server notes for findings | Logs and file reads can hold secrets and are large; only what an agent chooses to remember leaves the machine |
| Local store | One embeddb file per repo under `~/.kbve/context/`, BM25 full-text search | embeddb gained `full_text` in `e1e69c39d`; master and workers on a machine share one file |
| Shared store | `memory.notes` (`f1bc52b25`), beside the expiring `memory.entries` | Notes must outlive the 30-day cap of `memory.entries` or agents relearn the same facts |
| Notes never expire | Kept small by rule instead: same text updates, corrections supersede, recall capped near 2,000 chars, use counted for deliberate pruning | A timer loses facts; keeping everything returns stale notes and wastes tokens |
| Embeddings | Made by the server route with its internal key, passed into the SQL functions | The database never holds a provider key |
| Access | KBVE MCP tools on the caller's KBVE key, scopes `memory:read` / `memory:write` | Same key agents already use for mail and ops |
| Scope | `repo:kbve/workspace` and the like | Master and all workers on a repo share one pool |
| Context Mode code | Ideas only, no code | Elastic License 2.0 |
| Owning service | `services/agent`, `POST /v1/memory/{note,recall,supersede,forget}` | It is the agent-facing service that already holds provider keys server-side and verifies KBVE sessions; mail and the api gate are about other people's data |
| Embedding model | `openai/text-embedding-3-large` at 2048 dimensions through OpenRouter (`MEMORY_EMBED_URL`, `MEMORY_EMBED_KEY`, `MEMORY_EMBED_MODEL`) | One model for every scope; recall filters on the model, so changing it starts every scope empty rather than mixing spaces |

## What exists

- `crates/embeddb`: file opened with `full_text: true` gets `fts_index` /
  `fts_search` (BM25, substring fallback). DuckDB cannot open such a file, so
  the context store keeps its searchable text in a file of its own.
- `memory.notes` and `memory_note`, `memory_note_recall`,
  `memory_note_supersede`, `memory_note_forget`: service-role only, tested
  locally, mirrored in `schemas/sql/schema/memory/memory_notes.sql`, applied in
  production (#362).
- `schemas/proto/kbve/memory/v1/memory.proto` (`2b5abc754`, #363): note, recall,
  supersede and forget messages.
- `crates/kbve-context` (#366): section-keeping chunker, per-repo store under
  `default_dir()`, deduplicated per origin, session journal, summary and
  `Savings` byte count.
- `kbve-context` feature `memory`: `MemoryStore` in `~/.kbve/context/memory.fts.db`,
  conversation memory recalled by BM25 and vectors fused, deduplicated, corrected
  by `supersede`, use counted, never expired. The desktop app holds it on its own
  thread with ONNX embeddings on the CPU, which measured faster than CoreML for
  MiniLM; `KBVE_MEMORY_DEVICE=coreml` picks CoreML. The old LanceDB store is
  carried over once on start through the old sidecar, then renamed
  `lancedb.migrated` (#375).
- `services/mcp`: remote HTTP MCP over KBVE APIs; no memory tools yet.
- `services/agent` memory routes (#364): the owner is the verified session's
  `sub` or the key's owner, never a body field; text is checked before it is
  embedded; recall is a POST to the primary and trims its answer to
  `max_chars` as the function does. Keys need `memory:read` (recall) or
  `memory:write` (the rest), which `apikeys.keys` does not allow yet.

## Steps

1. **Apply `memory.notes` in production.** Play `dbmate-up` after reading the
   `dbmate-status` pending list; it applies every pending file.
2. **Proto `kbve.memory.v1`**: note, recall, supersede and forget requests and
   responses. Regenerate kbve-proto and proto-zod, rebuild the descriptor, mirror
   review.
3. **Server routes** over `memory_note*`, embedding server-side, in
   `services/agent` (done in code). To serve them: an image and deployment for
   `services/agent` with `SUPABASE_URL`, `SUPABASE_ANON_KEY`,
   `SUPABASE_SERVICE_ROLE_KEY`, `SUPABASE_JWT_SECRET` and a sealed
   `MEMORY_EMBED_KEY`.
4. **KBVE MCP tools** `remember` and `recall` with the two key scopes; a dbmate
   migration adds `memory:read` and `memory:write` to `apikeys.keys`.
5. **`crates/kbve-context`**: chunk output to ≤4 KB keeping Markdown sections
   and code blocks whole, index per repo, session journal of prompts, edits,
   commands and errors, a ≤2 KB summary for after compaction, and a count of
   bytes kept out of context.
6. **`kbve-desktop mcp`**: the desktop binary serves kbve-context as a local
   MCP server, as `handy` does.
7. **Hooks**: large reads and command dumps go through the context store;
   sessions recall shared notes at start and after compaction.
8. **One local store**: the desktop's `memory-sidecar` (LanceDB, CPU ONNX
   embeddings, TTL) folds into kbve-context; embeddings move to the CoreML
   execution provider.

Each step is tested locally before it lands.

## Sessions

| Ticket | Session | Waits on |
| ------ | ------- | -------- |
| #362 | `memory.notes` applied in production (done) | |
| #363 | `kbve.memory.v1` proto (done) | |
| #364 | memory routes on the server | the owning service (Open) |
| #365 | KBVE MCP `remember` / `recall` | #364 |
| #366 | `crates/kbve-context` (done) | |
| #367 | `kbve-desktop mcp` | nothing |
| #368 | hooks into Claude sessions | #365, #367 |
| #375 | memory-sidecar folds into kbve-context | nothing |

## Open

- `services/agent` has no image or deployment yet; the memory routes ship with
  the first one.
