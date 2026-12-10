//! MCP servers' tools in the agent's registry, beside the project's own: the fake server over
//! stdio, one that fails to start and one disabled. Calls come from a plain thread, as the
//! agent host's blocking threads make them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use krampsta_agent::{Access, Approval, Call, ServerState, ToolOutput, ToolServers, ToolSpec, Toolbox};
use krampsta_mcp::{McpServers, ServerConfig, ToolSet, Transport};
use krampsta_tools::Permissions;
use tokio_util::sync::CancellationToken;

/// The project's own tools, as far as this test cares: one that answers "local".
struct Local;

impl Toolbox for Local {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::from([ToolSpec {
            name: "read_file".into(),
            description: "Reads.".into(),
            parameters: serde_json::json!({}),
        }])
    }

    fn guidance(&self) -> Option<Arc<str>> {
        Some("Use tabs.".into())
    }

    fn run(&self, _: &str, _: &str, _: &Call<'_>) -> Result<ToolOutput, String> {
        Ok("local".to_owned().into())
    }
}

fn server(name: &str, args: &[&str], disabled: bool) -> ServerConfig {
    let transport = Transport::Stdio {
        command: env!("CARGO_BIN_EXE_krampsta-fake-mcp").into(),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        env: BTreeMap::new(),
        cwd: None,
    };
    ServerConfig { name: name.into(), transport, disabled }
}

fn started() -> (Arc<McpServers>, Arc<AtomicUsize>) {
    let changes = Arc::new(AtomicUsize::new(0));
    let counter = changes.clone();
    let configs = vec![server("fake", &[], false), server("broken", &["--crash"], false), server("off", &[], true)];
    let servers = McpServers::start(configs, Some("mcp.json".into())).unwrap();
    // As the window does in `setup`: a process takes longer to start than this takes.
    servers.set_notifier(Arc::new(move || _ = counter.fetch_add(1, Ordering::SeqCst)));
    let deadline = Instant::now() + Duration::from_secs(20);
    while servers.statuses().iter().any(|s| s.state == ServerState::Connecting) {
        assert!(Instant::now() < deadline, "the servers never finished connecting");
        std::thread::sleep(Duration::from_millis(10));
    }
    (servers, changes)
}

fn call(tools: &ToolSet, name: &str, arguments: &str) -> Result<ToolOutput, String> {
    let cancel = CancellationToken::new();
    tools.run(
        name,
        arguments,
        &Call { session: krampsta_core::SessionId(0), cancel: &cancel, approval: &Approval::Once, output: &|_| {} },
    )
}

#[test]
fn a_servers_tools_join_the_projects_and_ask_before_running() {
    let (servers, changes) = started();
    assert_eq!(servers.version(), 2, "one change per server that finished connecting");
    assert_eq!(changes.load(Ordering::SeqCst), 2, "and a wake for each");
    assert_eq!(servers.config_file(), Some(std::path::Path::new("mcp.json")));
    let statuses = servers.statuses();
    assert_eq!(statuses[0].name, "fake");
    assert!(
        statuses[0].reached.ends_with("krampsta-fake-mcp.exe") || statuses[0].reached.ends_with("krampsta-fake-mcp")
    );
    assert!(matches!(&statuses[0].state, ServerState::Ready { tools } if tools.len() == 5 && tools[0] == "echo"));
    assert!(statuses[1].reached.ends_with(" --crash"), "its arguments too: {}", statuses[1].reached);
    assert!(
        matches!(&statuses[1].state, ServerState::Failed(why) if why.contains("missing FAKE_TOKEN")),
        "{:?}",
        statuses[1]
    );
    assert_eq!(statuses[2].state, ServerState::Disabled);

    let tools = ToolSet::new(Some(Arc::new(Local)), servers);
    let specs = tools.specs();
    let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names[0], "read_file", "the project's own first");
    assert!(names.contains(&"mcp__fake__echo"), "{names:?}");
    assert!(!names.iter().any(|n| n.contains("broken") || n.contains("off")));
    let echo = specs.iter().find(|s| s.name == "mcp__fake__echo").unwrap();
    assert!(echo.description.contains("from the MCP server `fake`"));
    assert_eq!(echo.parameters["required"][0], "text");

    let Access::Ask { what } = tools.check("mcp__fake__echo", r#"{"text":"hi"}"#) else {
        panic!("an MCP call asks first")
    };
    assert!(what.starts_with("echo on the MCP server `fake`\n") && what.contains("\"text\": \"hi\""), "{what}");
    assert_eq!(call(&tools, "mcp__fake__echo", r#"{"text": "hi"}"#).unwrap().text, "hi");
    assert_eq!(call(&tools, "mcp__fake__fail", "{}"), Err("it failed on purpose".into()));
    assert_eq!(call(&tools, "read_file", "{}").unwrap().text, "local");
    // `Local` says nothing about MCP tools (the trait's default allows): they still ask.
    assert!(matches!(tools.check("mcp__fake__fail", "{}"), Access::Ask { .. }));
}

#[test]
fn the_users_rules_decide_and_always_is_saved() {
    let (servers, _) = started();
    let config = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("permissions.json"),
        r#"{"tools": {"allow": ["mcp__fake__e*"], "deny": ["mcp__fake__fail"]}}"#,
    )
    .unwrap();
    let rules = || Arc::new(Permissions::open_with(Some(config.path().to_owned())));
    let tools = ToolSet::new(Some(rules()), servers.clone());
    assert_eq!(tools.check("mcp__fake__echo", "{}"), Access::Allow(Approval::Rule("mcp__fake__e*".into())));
    assert!(matches!(tools.check("mcp__fake__fail", "{}"), Access::Deny(why) if why.contains("mcp__fake__fail")));
    assert!(
        matches!(tools.check("mcp__fake__big", "{}"), Access::Ask { what } if what.starts_with("big on the MCP server"))
    );

    tools.remember("mcp__fake__big", "{}").unwrap();
    assert_eq!(tools.check("mcp__fake__big", "{}"), Access::Allow(Approval::Rule("mcp__fake__big".into())));
    let reopened = ToolSet::new(Some(rules()), servers);
    assert!(matches!(reopened.check("mcp__fake__big", "{}"), Access::Allow(_)), "kept between launches");
}

#[test]
fn without_a_project_only_the_servers_tools_run() {
    let (servers, _) = started();
    let tools = ToolSet::new(None, servers);
    assert!(tools.specs().iter().all(|s| s.name.starts_with("mcp__")));
    assert_eq!(call(&tools, "mcp__fake__echo", r#"{"text": "no folder"}"#).unwrap().text, "no folder");
    assert!(call(&tools, "read_file", "{}").unwrap_err().contains("open one first"));
    assert!(call(&tools, "mcp__gone__x", "{}").unwrap_err().contains("isn't connected"));
}

#[test]
fn the_projects_guidance_passes_through_and_there_is_none_without_a_project() {
    let servers = McpServers::start(Vec::new(), None).unwrap();
    assert_eq!(ToolSet::new(Some(Arc::new(Local)), servers.clone()).guidance().as_deref(), Some("Use tabs."));
    assert_eq!(ToolSet::new(None, servers).guidance(), None);
}

#[test]
fn a_cancelled_call_stops() {
    let (servers, _) = started();
    let tools = ToolSet::new(None, servers);
    let cancel = CancellationToken::new();
    let stopper = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        stopper.cancel();
    });
    let started = Instant::now();
    let stopped = tools.run(
        "mcp__fake__slow",
        "{}",
        &Call { session: krampsta_core::SessionId(0), cancel: &cancel, approval: &Approval::Once, output: &|_| {} },
    );
    assert_eq!(stopped, Err("stopped".into()));
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// More tools of their own (as the browser): `act` asks, `look` doesn't.
struct Extra;

impl Toolbox for Extra {
    fn specs(&self) -> Arc<[ToolSpec]> {
        let spec =
            |name: &str| ToolSpec { name: name.into(), description: "Acts.".into(), parameters: serde_json::json!({}) };
        Arc::from([spec("browser_act"), spec("browser_look")])
    }

    fn run(&self, name: &str, _: &str, _: &Call<'_>) -> Result<ToolOutput, String> {
        Ok(format!("extra {name}").into())
    }

    fn check(&self, name: &str, _: &str) -> Access {
        if name == "browser_act" {
            Access::Ask { what: "act on the page".into() }
        } else {
            Access::Allow(Approval::NotNeeded)
        }
    }
}

#[test]
fn extra_tools_run_ask_as_they_say_and_yield_to_the_users_rules() {
    let servers = McpServers::start(Vec::new(), None).unwrap();
    let config = tempfile::tempdir().unwrap();
    std::fs::write(config.path().join("permissions.json"), r#"{"tools": {"deny": ["browser_look"]}}"#).unwrap();
    let rules = || Arc::new(Permissions::open_with(Some(config.path().to_owned())));
    let tools = ToolSet::new(Some(rules()), servers.clone()).with_extra(Arc::new(Extra));
    assert!(tools.specs().iter().any(|s| s.name == "browser_act"));
    assert_eq!(call(&tools, "browser_act", "{}").unwrap().text, "extra browser_act");
    assert_eq!(tools.check("browser_act", "{}"), Access::Ask { what: "act on the page".into() });
    assert!(matches!(tools.check("browser_look", "{}"), Access::Deny(_)), "deny wins over not asking");

    tools.remember("browser_act", "{}").unwrap();
    let reopened = ToolSet::new(Some(rules()), servers.clone()).with_extra(Arc::new(Extra));
    assert_eq!(reopened.check("browser_act", "{}"), Access::Allow(Approval::Rule("browser_act".into())));

    let bare = ToolSet::new(None, servers).with_extra(Arc::new(Extra));
    assert_eq!(bare.check("browser_look", "{}"), Access::Allow(Approval::NotNeeded), "no folder: its own answer");
}
