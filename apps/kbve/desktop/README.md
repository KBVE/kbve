# desktop

Moon id `kbve-desktop`.

Cross-platform desktop application. Tauri 2 + React 19 + Rust.

## Stack

| Layer       | Tech                                                        |
| ----------- | ----------------------------------------------------------- |
| Shell       | Tauri 2 (WebView)                                           |
| Frontend    | React 19, Vite 8, Tailwind 4, Zustand 5                     |
| Backend     | Rust, Tokio (async runtime)                                 |
| Concurrency | Actor model — DashMap registry, mpsc channels, watch status |

## Architecture

### View Lifecycle

```mermaid
stateDiagram-v2
    [*] --> Idle : register()
    Idle --> Running : Start command
    Running --> Paused : Stop command
    Paused --> Running : Start command
    Running --> Stopped : CancellationToken
    Paused --> Stopped : CancellationToken
    Stopped --> [*]
```

### Frontend View Routing

```mermaid
flowchart LR
    subgraph Sidebar
        A[General]
        B[Audio]
        C[Models]
        D[Shortcuts]
        E[About]
    end

    subgraph ViewHost["ViewHost (all mounted once)"]
        VA["GeneralView\n display: contents"]
        VB["AudioView\n display: none"]
        VC["ModelsView\n display: none"]
        VD["ShortcutsView\n display: none"]
        VE["AboutView\n display: none"]
    end

    A -- "setActiveView" --> Store[(Zustand\nApp Store)]
    B -- "setActiveView" --> Store
    C -- "setActiveView" --> Store
    D -- "setActiveView" --> Store
    E -- "setActiveView" --> Store

    Store -- "CSS display swap\n(O(1), no React)" --> ViewHost
```

### Backend Actor Message Flow

```mermaid
flowchart TB
    subgraph Frontend
        UI[React View Component]
    end

    subgraph Tauri["Tauri IPC"]
        CMD[view_start / view_stop\nview_update_config\nview_snapshot]
    end

    subgraph Backend["Rust Backend"]
        MGR["ViewManager\n(DashMap registry)"]

        subgraph Actor1["GeneralViewActor Task"]
            RX1[mpsc::Receiver]
            STATE1[Owned State\ntheme, language, etc.]
            TX1[watch::Sender]
        end

        subgraph Actor2["Future ViewActor Task"]
            RX2[mpsc::Receiver]
            STATE2[Owned State]
            TX2[watch::Sender]
        end
    end

    UI -- "invoke()" --> CMD
    CMD -- "ViewCommand" --> MGR
    MGR -- "cmd_tx.send()" --> RX1
    MGR -- "cmd_tx.send()" --> RX2
    RX1 --> STATE1
    RX2 --> STATE2
    STATE1 -- "status update" --> TX1
    STATE2 -- "status update" --> TX2
    TX1 -- "watch::Receiver" --> MGR
    TX2 -- "watch::Receiver" --> MGR
    MGR -- "Result / Snapshot" --> CMD
    CMD -- "JSON response" --> UI
```

### Frontend: O(1) View Renderer

React is used as a **one-time templating engine**. After initial mount:

- **ViewHost** mounts all views once. Navigation swaps CSS `display` — no React reconciliation.
- **Slot** components subscribe to Zustand stores and patch DOM nodes directly, bypassing the virtual DOM.
- **View registry** defines available views declaratively. Adding a view = registering a component.

```
src/
  engine/       # Slot, ViewHost, registry — the rendering core
  stores/       # Zustand stores (app state, settings)
  views/        # Individual view modules (micro-apps)
  components/   # Shared UI primitives (SettingsCard, ToggleSwitch, etc.)
```

### Backend: Actor-Based View System

Each view runs as an isolated **tokio task** that owns its state. No `Arc<Mutex<T>>`.

- **ViewActor trait** — implement `run()` to define your view's async loop
- **mpsc channels** — frontend sends typed `ViewCommand` messages (Start, Stop, UpdateConfig, PushData, GetSnapshot, Custom)
- **watch channels** — views publish `ViewStatus` changes (Idle, Running, Paused, Stopped)
- **DashMap** — lock-free view registry, concurrent reads without contention
- **CancellationToken** — per-view graceful shutdown

```
src-tauri/src/
  views/
    mod.rs        # Module root, register_all()
    view.rs       # ViewActor trait
    command.rs    # ViewCommand enum, ViewStatus, ViewSnapshot
    handle.rs     # ViewHandle (channels + cancel token)
    manager.rs    # ViewManager (DashMap registry)
    general.rs    # Concrete: GeneralViewActor
  lib.rs          # Tauri setup, managed state, command handlers
```

### Tauri Commands

| Command              | Description                        |
| -------------------- | ---------------------------------- |
| `view_start`         | Send Start to a view actor         |
| `view_stop`          | Send Stop to a view actor          |
| `view_status`        | Get current ViewStatus             |
| `view_snapshot`      | Get full state snapshot from actor |
| `view_update_config` | Push config update into actor      |
| `view_list`          | List all views + statuses          |

### Rust crates without Tauri

`src-tauri/core` (`kbve-desktop-core`) holds what needs no window and no speech
engine: the session, the dashboard requests, the alert watch, the Discord sidecar
client, the terminal's PTYs. `src-tauri/src` keeps the Tauri commands over them.
Put new logic in `core` when it can run there: `kbve-desktop-rust-check` runs
clippy and the tests of `core` and `handy` on Linux, while the app's own run only
locally. No test in the app or in `core` may reach tmux.

### `handy` and agent sessions

`src-tauri/handy` (`kbve-handy`) holds the `handy` command and everything that runs
tmux, git worktrees and the forge, without Tauri, so `kbve-desktop-rust-check` tests it on
Linux. The app re-exports it as `devops` and `cli`. A test that reaches the session
server or handy's state folder belongs there: only that crate's tests get a throwaway
socket.

## Development

```bash
# From monorepo root
moon run kbve-desktop:dev         # tauri dev (vite on 1421)
moon run kbve-desktop:build       # frontend build
moon run kbve-desktop:check-core  # tests of the two crates without Tauri, as CI runs them
moon run kbve-desktop:rust-lint   # clippy -D warnings on src-tauri
moon run kbve-desktop:sidecar-lint  # clippy -D warnings on the discord sidecar
moon run kbve-desktop:rust-test   # cargo test on src-tauri
moon run kbve-desktop:build-sidecars  # discord, llm, mistralrs, tts, kokoro (slow the first time)
moon run kbve-desktop:bundle      # sidecars + full desktop bundle
```

`dev` runs `build-sidecars` first, which skips a sidecar newer than its sources.
Started without moon, the app runs without the missing ones, and their features
report "unavailable" with the command that builds them.

### Context store over MCP

`kbve-desktop mcp` serves the repo's local context store (`crates/kbve-context`,
one file per repo under `~/.kbve/context/`) over stdio MCP, so every session on
the machine shares it. Tools: `ctx_run` (run a command, store its output, return
only the chunks matching a query), `ctx_index` (a file or text), `ctx_search`,
`ctx_summary` (the session's journal, for after compaction) and `ctx_savings`.

```json
{ "mcpServers": { "ctx": { "command": "kbve-desktop", "args": ["mcp"] } } }
```

The repo comes from `--repo`, `KBVE_CONTEXT_REPO`, `HANDY_REPO` or the origin
remote; the session from `--session`, `KBVE_CONTEXT_SESSION`, `HANDY_SESSION` or
the worktree's name.

### Alert notifications

While signed in, `src-tauri/core/src/alert_watch/` asks kbve.com every 30 seconds what
is firing and raises one macOS notification per answer that holds a newly started
alert (`rules.rs` decides which are new). It runs in Rust because macOS suspends a
page hidden for some minutes.

Only the page refreshes the session. The watch asks it to, by event, when the
token is near its end or was refused: at most once a minute for the first three
times, then every ten minutes or once the window is shown. Until a new token
comes, the Dashboard's Alerts card says "Not watched". On macOS closing the main
window hides it, so the page is there to be asked.

### Workers in Discord

`src-tauri/handy/src/devops/worker_snapshot.rs` keeps one GitLab note, on a confidential
tracking issue, that the discordsh bot reads for `/gl agents`. It holds each
running worker's issue and MR numbers, state and start time, and this machine's
anonymous id; no titles, paths or names. The note is checked once a minute and
edited when something changed, or after 10 minutes so the bot can tell a quiet
desktop from a closed one (25 minutes without an edit reads as offline). Only the
app's own GitLab token (`kbve-desktop-gitlab` in the keychain) publishes it.

### Adding a New View

1. **Backend** — Create `src-tauri/src/views/myview.rs`, implement `ViewActor` trait, register in `mod.rs`
2. **Frontend** — Create `src/views/myview.tsx`, register in `src/views/index.ts` via `registerView()`

The view's actor task owns all mutable state. The frontend component mounts once and never unmounts.
