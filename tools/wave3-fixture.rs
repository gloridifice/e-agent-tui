//! JSONL worker for the Windows ConPTY integration driver. No tools or network.
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, BufRead, Write},
    path::Path,
    time::{Duration, Instant},
};

fn emit(value: Value) {
    println!("{value}");
    io::stdout().flush().unwrap();
}

fn input() -> impl Iterator<Item = Value> {
    io::stdin()
        .lock()
        .lines()
        .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
}

fn log(backend: &str, value: Value) {
    let path = std::env::var_os("WAVE3_WIRE").expect("disposable fixture log");
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    file.write_all(format!("{}\n", json!({"backend":backend,"data":value})).as_bytes())
        .unwrap();
}

fn gate(path: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !Path::new(path).exists() {
        assert!(Instant::now() < deadline, "test did not release {path}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn pi(args: &[String]) {
    let dir = args
        .windows(2)
        .find(|arg| arg[0] == "--session-dir")
        .unwrap()[1]
        .clone();
    let resume = args
        .windows(2)
        .find(|arg| arg[0] == "--session")
        .map(|arg| arg[1].clone());
    let session = resume
        .clone()
        .unwrap_or_else(|| format!("{dir}/pi-fixture.jsonl"));
    let cwd = std::env::current_dir().unwrap();
    log("pi", json!({"start":true,"resume":resume}));
    let model = json!({"id":"pi-model","name":"Pi Fixture Model","provider":"pi-fixture","contextWindow":65536});
    let mut turn = 0;
    for msg in input() {
        log("pi", msg.clone());
        let cmd = msg["type"].as_str().unwrap();
        let id = &msg["id"];
        let reply = |data| {
            emit(json!({"id":id,"type":"response","command":cmd,"success":true,"data":data}))
        };
        match cmd {
            "get_state" => {
                if resume.is_some() && Path::new("hold-resume").exists() {
                    gate("release-resume");
                }
                reply(
                    json!({"sessionId":"pi-fixture-id","sessionFile":session,"isStreaming":false,"model":model,"thinkingLevel":"off"}),
                );
            }
            "get_messages" if resume.is_some() => reply(
                json!({"messages":[{"role":"assistant","content":[{"type":"text","text":"NATIVE-SNAPSHOT-MUST-NOT-DISPLAY"}]}]}),
            ),
            "get_messages" => reply(json!({"messages":[]})),
            "get_commands" => {
                reply(json!({"commands":[{"name":"__pie_side_v1","source":"extension"}]}))
            }
            "get_available_models" => reply(json!({"models":[model]})),
            "get_session_stats" => reply(json!({"sessionId":"pi-fixture-id","cost":0})),
            "prompt" => {
                let text = msg["message"].as_str().unwrap();
                if let Some(request) = text.strip_prefix("/__pie_side_v1 ") {
                    let request: Value = serde_json::from_str(request).unwrap();
                    assert_eq!(request["kind"], "new");
                    reply(json!({"disposition":"handled"}));
                    let status = json!({"id":request["id"],"protocol":1,"outcome":"ready","cwd":cwd,
                        "persisted":false,"parent":session,"editor":""});
                    emit(
                        json!({"type":"extension_ui_request","id":"side-status","method":"setStatus","statusKey":"pie-side-v1","statusText":status.to_string()}),
                    );
                    continue;
                }
                turn += 1;
                if text == "uncertain-input" {
                    return;
                }
                if !Path::new(&session).exists() {
                    fs::write(
                        &session,
                        format!(
                            "{}\n",
                            json!({"type":"session","version":3,"id":"pi-fixture-id","cwd":cwd})
                        ),
                    )
                    .unwrap();
                }
                reply(json!({"disposition":"started"}));
                emit(json!({"type":"agent_start"}));
                emit(
                    json!({"type":"message_end","message":{"role":"user","content":[{"type":"text","text":text}]}}),
                );
                emit(json!({"type":"turn_start"}));
                if text == "pi-first" {
                    gate("release-pi");
                }
                if text == "split-main-progress" {
                    gate("release-split-main");
                }
                let answer = format!("Pi fixture reply {turn}");
                let message = json!({"role":"assistant","content":[{"type":"text","text":answer}],"stopReason":"stop"});
                emit(json!({"type":"message_end","message":message}));
                emit(json!({"type":"turn_end","message":message}));
                emit(json!({"type":"agent_settled"}));
            }
            _ => reply(json!({})),
        }
    }
}

fn codex() {
    let cwd = std::env::current_dir().unwrap();
    let thread =
        json!({"id":"w3-thread","cwd":cwd,"preview":"","createdAt":0,"status":{"type":"idle"}});
    let settle = |turn: u32, status: &str| {
        emit(
            json!({"method":"turn/completed","params":{"threadId":"w3-thread","turn":{"id":format!("turn-{turn}"),"status":status,"items":[]}}}),
        );
    };
    let finish = move |turn: u32| {
        let turn_id = format!("turn-{turn}");
        let answer = format!("Codex fixture reply {turn}");
        emit(
            json!({"method":"item/completed","params":{"threadId":"w3-thread","turnId":turn_id,"item":{"id":"answer","type":"agentMessage","text":answer}}}),
        );
        settle(turn, "completed");
    };
    log("codex", json!({"start":true}));
    let mut turn = 0;
    let mut constrained = false;
    for msg in input() {
        log("codex", msg.clone());
        let id = &msg["id"];
        let method = msg["method"].as_str();
        let reply = |result| emit(json!({"id":id,"result":result}));
        match method {
            Some("initialize") => {
                if Path::new("candidate-holds").exists() {
                    gate("release-candidate");
                }
                if Path::new("candidate-fails").exists() {
                    gate("release-failure");
                    emit(
                        json!({"id":id,"error":{"code":-32602,"message":"fixture candidate refused"}}),
                    );
                    return;
                }
                reply(json!({"userAgent":"codex-fixture"}));
            }
            Some("initialized") => {}
            Some("thread/start" | "thread/resume") => {
                let params = &msg["params"];
                constrained = params["sandbox"] == "read-only";
                if constrained {
                    assert_eq!(method, Some("thread/start"));
                    assert_eq!(params["approvalPolicy"], "never");
                    assert_eq!(params["ephemeral"], true);
                    assert!(params["dynamicTools"].as_array().is_none_or(Vec::is_empty));
                    assert_eq!(params["config"]["features.multi_agent"], false);
                    assert!(std::env::var_os("EAGENT_APP_BRIDGE_URL").is_none());
                    assert!(std::env::var_os("EAGENT_APP_BRIDGE_TOKEN").is_none());
                    log("codex", json!({"constrained_env_ok": true}));
                }
                let kind = if constrained && Path::new("widen-child").exists() {
                    "workspaceWrite"
                } else {
                    "readOnly"
                };
                reply(
                    json!({"cwd":cwd,"model":"codex-model","modelProvider":"codex-fixture","thread":thread,
                    "sandbox":{"type":kind,"networkAccess":false},"approvalPolicy":if constrained { "never" } else { "on-request" }}),
                );
            }
            Some("thread/read") => reply(json!({"thread":thread})),
            Some("thread/turns/list") => reply(
                json!({"data":[{"id":"history","status":"completed","items":[{"id":"snapshot-answer","type":"agentMessage","text":"CODEX-SNAPSHOT-MUST-NOT-DISPLAY"}]}]}),
            ),
            Some("model/list") => reply(
                json!({"data":[{"model":"codex-model","displayName":"Codex Fixture Model","description":"fixture","hidden":false,"defaultReasoningEffort":"medium","supportedReasoningEfforts":[]}]}),
            ),
            Some("turn/start") => {
                turn += 1;
                reply(
                    json!({"turn":{"id":format!("turn-{turn}"),"status":"inProgress","items":[]}}),
                );
                let text = msg["params"]["input"][0]["text"].as_str().unwrap();
                if constrained {
                    let params = &msg["params"];
                    assert_eq!(params["approvalPolicy"], "never");
                    assert_eq!(
                        params["sandboxPolicy"],
                        json!({"type":"readOnly","networkAccess":false})
                    );
                    assert!(
                        !Path::new("widen-child").exists(),
                        "widened child reached turn/start"
                    );
                    assert!(text.starts_with("<e_delegated_child>\n"));
                    let (_, brief) = text.split_once("\n</e_delegated_child>\n\n<delegated_task>\n").unwrap();
                    let brief = brief.strip_suffix("\n</delegated_task>").unwrap();
                    if brief == "lose-transport" {
                        return;
                    }
                    if let Some(name) = brief.strip_prefix("await-release-") {
                        let release = format!("release-{name}");
                        std::thread::spawn(move || {
                            gate(&release);
                            finish(turn);
                        });
                    } else if !brief.starts_with("await-interrupt") {
                        finish(turn);
                    }
                } else if text == "hold native parent" {
                    gate("release-parent");
                    finish(turn);
                } else if text.contains("\n<e_task_result>\n") && Path::new("hold-delivery").exists() {
                    gate("release-delivery");
                    if Path::new("disconnect-delivery").exists() {
                        return;
                    }
                    finish(turn);
                } else if text.starts_with("codex-first") {
                    emit(
                        json!({"id":101,"method":"item/commandExecution/requestApproval","params":{"threadId":"w3-thread","turnId":"turn-1","itemId":"approval","cwd":cwd,"command":"echo review-only-fixture","reason":"No command will execute"}}),
                    );
                } else {
                    finish(turn);
                }
            }
            Some("turn/interrupt") if constrained => {
                assert_eq!(
                    msg["params"],
                    json!({"threadId":"w3-thread","turnId":format!("turn-{turn}")})
                );
                reply(json!({}));
                if Path::new("hold-interrupt").exists() {
                    gate("release-interrupt");
                }
                log("codex", json!({"interrupt_settled":true}));
                settle(turn, "interrupted");
            }
            None if id == 101 => {
                assert_eq!(msg["result"]["decision"], "decline");
                finish(turn);
                std::thread::spawn(|| {
                    gate("release-stale");
                    emit(
                        json!({"method":"item/completed","params":{"threadId":"w3-thread","turnId":"turn-1","item":{"id":"stale","type":"agentMessage","text":"RETIRED-CODEX-EVENT"}}}),
                    );
                    log("codex", json!({"stale":true}));
                });
            }
            _ => panic!("unexpected Codex input: {msg}"),
        }
    }
}

fn antigravity() {
    let cwd = std::env::current_dir().unwrap();
    let append = Path::new("advertise-append").exists();
    log("antigravity", json!({"start":true}));
    for msg in input() {
        log("antigravity", msg.clone());
        let id = &msg["id"];
        let reply = |result| emit(json!({"jsonrpc":"2.0","id":id,"result":result}));
        match msg["method"].as_str() {
            Some("initialize") => {
                let mut capabilities = json!({});
                if append {
                    capabilities["_meta"] = json!({"antigravity":{"systemPrompt":{"append":true}}});
                }
                reply(json!({"protocolVersion":1,"agentCapabilities":capabilities}));
            }
            Some("session/new") => {
                reply(json!({"sessionId":"acp-fixture","cwd":cwd,"models":{"currentModelId":"acp-model","availableModels":[{"modelId":"acp-model","name":"ACP Fixture Model"}]}}));
            }
            Some("session/prompt") => {
                let text = msg["params"]["prompt"][0]["text"].as_str().unwrap();
                let answer = if text.contains("\n<e_task_result>\n") {
                    let task = text.split_once("\n<e_task_result>\n").unwrap().1.split_once("\n</e_task_result>").unwrap().0;
                    let task: Value = serde_json::from_str(task).unwrap();
                    if Path::new("hold-delivery").exists() {
                        gate(&format!("release-{}", task["task_id"].as_str().unwrap()));
                    }
                    "ACP fixture received result"
                } else {
                    gate("release-parent");
                    "ACP fixture parent turn settled"
                };
                emit(json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-fixture","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":answer}}}}));
                reply(json!({"stopReason":"end_turn"}));
            }
            _ => panic!("unexpected ACP input: {msg}"),
        }
    }
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.first().is_some_and(|arg| arg == "app-server") {
        codex();
    } else if args.first().is_some_and(|arg| arg == "acp") {
        antigravity();
    } else if let Some(script) = std::env::var_os("WAVE4_PI_JS") {
        assert!(std::process::Command::new("node")
            .arg(script)
            .args(&args)
            .status()
            .unwrap()
            .success());
    } else {
        pi(&args);
    }
}
