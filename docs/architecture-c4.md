# Krampsta — C4 architecture

Krampsta is a native Rust desktop coding agent. A developer opens local workspaces, chats with a selected model, and reviews the agent’s tool requests and proposed edits. One desktop executable hosts the UI, agent orchestration, and integration adapters; it stores history locally and delegates model inference, browser rendering, and execution of external commands to other systems or processes.

## Context

```mermaid
C4Context
    Person(dev, "Developer", "Works in local code repositories")
    System(krampsta, "Krampsta", "Native desktop coding agent")
    System_Ext(models, "Model providers", "OpenAI and compatible endpoints, ChatGPT, Anthropic, GitHub Copilot")
    System_Ext(mcpServers, "MCP servers", "Configured local processes or HTTP services")
    System_Ext(workspace, "Local workspace", "Developer-owned files and Git repositories")
    System_Ext(runtime, "Local runtime tools", "Installed browser, shells, Git and project commands")
    System_Ext(web, "Web endpoints", "Sites and local web apps selected at runtime")
    System_Ext(keychain, "OS keychain", "Credential storage")

    Rel(dev, krampsta, "Sends prompts, reviews changes and decides permissions")
    Rel(krampsta, models, "Sends conversation context and tool results; receives streamed replies and tool calls")
    Rel(krampsta, mcpServers, "Discovers and calls tools; receives results")
    Rel(krampsta, workspace, "Reads project files and applies accepted edits")
    Rel(krampsta, runtime, "Drives browser and terminal sessions; runs Git and project commands")
    Rel(krampsta, web, "Fetches text directly or loads pages through the browser")
    Rel(krampsta, keychain, "Reads and stores provider credentials")
```

- **Developer and Krampsta** — the developer works through the native window; see [`README.md`](../README.md) and [`crates/krampsta-app/src/main.rs`](../crates/krampsta-app/src/main.rs).
- **Model providers and OS keychain** — model and account integrations live in [`crates/krampsta-providers/`](../crates/krampsta-providers/), including the credential adapter in [`src/secrets.rs`](../crates/krampsta-providers/src/secrets.rs). The providers and keychain are not owned by Krampsta.
- **MCP servers** — user-configured integrations accessed by the client in [`crates/krampsta-mcp/`](../crates/krampsta-mcp/).
- **Local workspace, runtime tools, and web endpoints** — workspace files, Git, command execution, and direct HTTP fetches are accessed by [`crates/krampsta-tools/`](../crates/krampsta-tools/); browser and interactive shell integration live in [`crates/krampsta-browser/`](../crates/krampsta-browser/) and [`crates/krampsta-terminal/`](../crates/krampsta-terminal/).

## Containers

```mermaid
C4Container
    Person(dev, "Developer", "Uses the desktop window")
    System_Boundary(appBoundary, "Krampsta") {
        Container(desktop, "Desktop executable", "Rust 2024, Rune, Tokio", "Hosts the UI, agent runs and integration clients")
        ContainerDb(localData, "Local app data", "Filesystem: JSON, PNG and logs", "Session history, attachments, settings and tool configuration")
    }
    System_Ext(models, "Model providers", "Model and account APIs")
    System_Ext(mcpServers, "MCP servers", "Local processes or HTTP services")
    System_Ext(browser, "Headless browser", "Installed Chrome or Edge process")
    System_Ext(commands, "Shells and command-line tools", "Local shell, Git and project processes")
    System_Ext(workspace, "Local workspace", "Project files and Git metadata")
    System_Ext(web, "Web endpoints", "Sites and local web apps")
    System_Ext(keychain, "OS keychain", "System credential service")

    Rel(dev, desktop, "Uses native views for chat, review and tool controls")
    Rel(desktop, localData, "Reads and writes session files, attachments and configuration")
    Rel(desktop, workspace, "Reads files and writes accepted changes via the filesystem")
    Rel(desktop, models, "Sends requests and receives streamed model events over HTTP/SSE")
    Rel(desktop, mcpServers, "Exchanges tool discovery requests, calls and results via MCP stdio or Streamable HTTP")
    Rel(desktop, browser, "Sends navigation and input; receives page events and frames via CDP over WebSocket")
    Rel(desktop, commands, "Exchanges terminal input and output via PTY; runs Git and agent commands as subprocesses")
    Rel(commands, workspace, "Reads or modifies project files and Git metadata when invoked")
    Rel(desktop, web, "Fetches pages as text over HTTP(S)")
    Rel(browser, web, "Loads pages and resources over HTTP(S)")
    Rel(desktop, keychain, "Reads, saves and removes credentials through the OS keyring API")
```

- **Desktop executable** — `krampsta` is the binary declared in [`crates/krampsta-app/Cargo.toml`](../crates/krampsta-app/Cargo.toml). Its [entry point](../crates/krampsta-app/src/main.rs) wires the native window and adapters together. Headless tooling is a mode of this binary, not a second application.
- **Local app data** — [`crates/krampsta-store/`](../crates/krampsta-store/) persists sessions, message images and settings. [`crates/krampsta-tools/`](../crates/krampsta-tools/) owns permission rules and the command log; [`crates/krampsta-mcp/`](../crates/krampsta-mcp/) handles MCP configuration. This is a logical datastore on disk, not a database process.
- **Local external processes and workspace** — [`crates/krampsta-browser/src/launch.rs`](../crates/krampsta-browser/src/launch.rs) launches the browser; [`crates/krampsta-terminal/`](../crates/krampsta-terminal/) handles interactive PTYs. [`crates/krampsta-tools/`](../crates/krampsta-tools/) handles agent commands and workspace/Git access separately from the interactive terminal.
- **External services** — adapters in [`crates/krampsta-providers/`](../crates/krampsta-providers/) and [`crates/krampsta-mcp/`](../crates/krampsta-mcp/) connect to model APIs, the keychain, and configured MCP servers. Web requests originate in the desktop fetch tool or the browser process.

## Components

```mermaid
C4Component
    Container_Boundary(desktop, "Krampsta desktop executable") {
        Component(bootstrap, "Bootstrap", "krampsta-app", "Wires the native window and concrete adapters")
        Component(ui, "Desktop UI", "krampsta-ui / Rune", "Renders chat, workspace tools and review panels")
        Component(agent, "Agent host and contracts", "krampsta-agent / Tokio", "Runs and cancels turns; carries events and permission requests")
        Component(core, "Session domain", "krampsta-core", "Models messages, events and session transitions")
        Component(providers, "Model adapters", "krampsta-providers", "Catalog, accounts and streaming engines")
        Component(tools, "Workspace tools", "krampsta-tools", "Files, Git, commands and permission rules")
        Component(mcp, "MCP and tool routing", "krampsta-mcp", "Connects servers and composes toolboxes")
        Component(browser, "Browser adapter", "krampsta-browser", "Drives the browser and exposes its live view")
        Component(terminal, "Terminal adapter", "krampsta-terminal", "Manages interactive shells and screen snapshots")
        Component(store, "File store", "krampsta-store", "Persists sessions, attachments and settings")
    }

    Rel(bootstrap, ui, "Supplies startup settings, workspace opener and adapter instances")
    Rel(bootstrap, providers, "Builds the provider catalog")
    Rel(bootstrap, mcp, "Starts the MCP client and configures tool routing")
    Rel(bootstrap, tools, "Opens workspaces and loads permission rules")
    Rel(bootstrap, browser, "Creates the shared browser adapter")
    Rel(bootstrap, terminal, "Creates the interactive shell manager")
    Rel(bootstrap, store, "Opens local persistence and loads settings")
    Rel(ui, agent, "Starts and steers runs, answers permission prompts and polls events")
    Rel(ui, core, "Applies events and renders session state")
    Rel(agent, core, "Uses session, message and event types in run orchestration")
    Rel(agent, providers, "Starts model turns through AgentEngine; receives streaming events")
    Rel(agent, mcp, "Dispatches tool calls through the composed Toolbox when configured")
    Rel(mcp, tools, "Routes workspace calls through the Toolbox contract")
    Rel(mcp, browser, "Routes browser calls through the extra Toolbox contract")
    Rel(ui, mcp, "Reads server status and changes configuration through ToolServers")
    Rel(ui, browser, "Sends input and receives live frames through BrowserView")
    Rel(ui, terminal, "Sends keystrokes and reads screen state through Terminals")
    Rel(ui, store, "Loads and saves session state through SessionStore")
```

- **Bootstrap** — [`crates/krampsta-app/src/main.rs`](../crates/krampsta-app/src/main.rs) constructs the adapters, wraps workspace tools, and supplies them to the UI.
- **Desktop UI** — [`crates/krampsta-ui/`](../crates/krampsta-ui/) owns window state, views, approvals and change review.
- **Agent host and contracts** — [`crates/krampsta-agent/`](../crates/krampsta-agent/) defines the interfaces used to connect adapters, runs the agent off the UI thread, and includes the simulated engine.
- **Session domain** — [`crates/krampsta-core/`](../crates/krampsta-core/) defines sessions, messages and events; `Session::apply` reduces events into session state.
- **Model adapters** — [`crates/krampsta-providers/`](../crates/krampsta-providers/) implements provider selection, account flows, and streamed model/tool turns.
- **Workspace tools** — [`crates/krampsta-tools/`](../crates/krampsta-tools/) reads project data, proposes edits, applies accepted writes, and runs commands under permission rules.
- **MCP and tool routing** — [`crates/krampsta-mcp/`](../crates/krampsta-mcp/) manages MCP connections and combines workspace, MCP and optional browser tools.
- **Browser adapter** — [`crates/krampsta-browser/`](../crates/krampsta-browser/) implements agent browser tools and supplies the UI’s live browser view.
- **Terminal adapter** — [`crates/krampsta-terminal/`](../crates/krampsta-terminal/) hosts the user’s shell in a PTY and builds screen snapshots with `alacritty_terminal`.
- **File store** — [`crates/krampsta-store/`](../crates/krampsta-store/) implements `SessionStore` with versioned JSON session files and separate image files.

## Notes

- Component arrows show **runtime use**, not Cargo dependencies. For example, the UI calls `SessionStore` from `krampsta-agent`; it does not import `krampsta-store`. Bootstrap selects the concrete implementation. If MCP initialization fails, bootstrap uses the workspace toolbox without the composed tool set. The browser's tools join only through that tool set, so the agent then runs without them too.
- Tool permission and edit review are separate: permission checks can allow, ask or deny before a tool runs, while `edit_file` prepares a proposal rather than writing it. A disposable copy used for checking pending changes is not itself a sandbox.
- There is no Krampsta-owned backend service, database server or message broker in the desktop startup path. Worker threads and async runtimes are part of the executable. Model endpoints, MCP servers, installed tools and the sites visited in any particular deployment are **unknown** from the repository alone.
- See [`arquitectura.md`](arquitectura.md) for implementation details and [`AGENTS.md`](../AGENTS.md) for dependency and development rules.
