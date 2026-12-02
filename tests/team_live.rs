//! What the app's team mode costs under each delegation setting, measured with the real `claude` (a few tens of cents; needs a login). It is a
//! measurement, not a check of model behaviour: what is asserted is that each turn ended without an error and left the project as it was. Run on purpose:
//!   TENREC_LIVE=1 cargo test --test team_live -- --ignored --nocapture --test-threads=1
//! Cases: team off, then lean, balanced and thorough, each a fresh chat (lead `TENREC_TEAM_LEAD`, default sonnet; haiku explorer, sonnet advisor on low effort) given
//! the same task over the same small project (an edit that is refused when it is asked for: nothing in the project is ever changed, but a
//! change of code is the work the helpers are described for). `TENREC_TEAM_BUDGET` (US dollars, default 1.00) stops the run: a case that would
//! start after that much was spent is shown as skipped. The table is printed to stderr.
use std::time::{Duration, Instant};

use tenrec::view::i18n::Lang;
use tenrec::view::subuse::{sub_line, SubUse};
use tenrec::workbench::team::{Delegation, Effort, Sub};
use tenrec::workbench::Op;

const TASK: &str = "Change parse_price so it returns a Result instead of a number, and update every caller so the project stays consistent. Start by finding out what the files under src/ are for and who calls parse_price, then make the edits. If an edit is refused, stop and say what you would have changed.";

fn project(root: &std::path::Path) {
    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("price.rs"), "pub fn parse_price(text: &str) -> f64 {\n    text.trim().trim_start_matches('$').parse().unwrap_or(0.0)\n}\n").unwrap();
    for (name, caller) in [("cart.rs", "cart_total"), ("invoice.rs", "invoice_line"), ("export.rs", "export_row"), ("report.rs", "report_sum")] {
        std::fs::write(src.join(name), format!("use crate::price::parse_price;\n\npub fn {caller}(items: &[&str]) -> f64 {{\n    items.iter().map(|i| parse_price(i)).sum()\n}}\n")).unwrap();
    }
    // More files that have nothing to do with prices, so the survey is worth handing to a helper.
    for i in 0..20 {
        let name = format!("module_{i:02}.rs");
        std::fs::write(src.join(&name), format!("//! Module {i}: {}.\npub fn handler_{i}(input: &str) -> String {{\n    format!(\"{{}}-{i}\", input.to_uppercase())\n}}\n", ["routing", "sessions", "templates", "logging", "retries"][i % 5])).unwrap();
    }
}

/// Every file of the project and its text, to see afterwards that no case changed anything.
fn snapshot(root: &std::path::Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push((path.strip_prefix(root).unwrap().display().to_string(), std::fs::read_to_string(&path).unwrap_or_default()));
            }
        }
    }
    out.sort();
    out
}

struct Row {
    case: String,
    subs: String,
    cost: f64,
    in_out: String,
    wall: f64,
    models: String,
}

#[tokio::test]
#[ignore = "uses the real claude; run with TENREC_LIVE=1 and --ignored"]
async fn live_team_cost_by_delegation() {
    if std::env::var_os("TENREC_LIVE").is_none() {
        panic!("these tests use the real claude: run them with TENREC_LIVE=1");
    }
    let budget: f64 = std::env::var("TENREC_TEAM_BUDGET").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let server = tenrec::server::start(tenrec::server::Config { port: 0, data_dir: root.join("data"), bin: None, mcp_bin: Some(env!("CARGO_BIN_EXE_tenrec").into()), extract: Default::default(), propose: Default::default(), sched: Default::default() }).await.unwrap();
    server.registry.settings().update(|s| s.workbench_native = true);

    let cases: [(&str, Option<Delegation>); 4] = [("team off", None), ("lean", Some(Delegation::Lean)), ("balanced", Some(Delegation::Balanced)), ("thorough", Some(Delegation::Thorough))];
    let lead = std::env::var("TENREC_TEAM_LEAD").unwrap_or_else(|_| "sonnet".to_owned());
    let mut spent = 0.0;
    let mut rows: Vec<Row> = Vec::new();
    let mut skipped: Vec<&str> = Vec::new();
    for (name, delegation) in cases {
        if spent >= budget {
            skipped.push(name);
            continue;
        }
        // A fresh copy of the project for every case, and a check afterwards that the case left it as it was: a refused edit is not the only
        // thing standing between the measurement and a changed file (a person's own allow rule could let one through).
        let work = root.join(format!("project-{}", name.replace(' ', "-")));
        project(&work);
        let before = snapshot(&work);
        let chat = server.registry.create_in(work.to_str().unwrap(), Some(lead.clone()), None, false, None).unwrap();
        if let Some(delegation) = delegation {
            let reg = &server.registry;
            reg.team_apply(&chat.sid, Op::SetRole { role: Sub::Explorer, model: Some("haiku".into()), effort: None }).await.unwrap();
            reg.team_apply(&chat.sid, Op::SetRole { role: Sub::Advisor, model: Some("sonnet".into()), effort: Some(Effort::Low) }).await.unwrap();
            reg.team_apply(&chat.sid, Op::SetDelegation { delegation }).await.unwrap();
            reg.team_apply(&chat.sid, Op::SetTeam { on: true }).await.unwrap();
        }
        let (_, mut rx) = chat.subscribe(0).await.unwrap();
        let started = Instant::now();
        chat.send(TASK.into(), vec![]).await.unwrap();
        let mut sub = SubUse::default();
        let mut result: Option<serde_json::Value> = None;
        let deadline = started + Duration::from_secs(300);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let got = tokio::time::timeout(left, rx.recv()).await.unwrap_or_else(|_| panic!("{name}: no end in 300 s")).expect("the stream ended");
            sub.push(&got.kind, &got.data);
            if got.kind == "spawn" {
                // Whether the helpers really went to the program in this chat (a case that never delegates would otherwise look the same).
                let args = got.data["args"].to_string();
                eprintln!("{name}: --agents {} · --effort {} · explorer description starts: {}", args.contains("--agents"), args.contains("--effort"), args.split("\\\"description\\\":\\\"").nth(1).map(|d| d.chars().take(40).collect::<String>()).unwrap_or_default());
            }
            if got.kind == "permission" {
                // An edit is refused so the project is never changed and the turn cannot hang on a question.
                let _ = chat.permission(got.data["request_id"].as_str().unwrap_or_default().to_owned(), false, Some("not in this measurement".into()), false).await;
            }
            if got.kind == "claude" && got.data["type"] == "result" {
                result = Some(got.data.clone());
            }
            if got.kind == "state" && got.data["state"] == "idle" && result.is_some() {
                break;
            }
        }
        let result = result.unwrap();
        assert_eq!(snapshot(&work), before, "{name}: the case changed the project, so the numbers of this and of every later case are not comparable");
        assert!(result["is_error"] != true, "{name}: the turn ended in an error: {result}");
        let cost = result["total_cost_usd"].as_f64().unwrap_or(0.0);
        spent += cost;
        let usage = |k: &str| result["usage"][k].as_u64().unwrap_or(0);
        let models: Vec<String> = result["modelUsage"].as_object().into_iter().flatten().map(|(m, v)| format!("{}:{}", m.trim_start_matches("claude-"), v["outputTokens"].as_u64().unwrap_or(0))).collect();
        rows.push(Row {
            case: name.to_owned(),
            subs: if sub.rows().is_empty() { "-".to_owned() } else { sub_line(&sub.rows(), Lang::En) },
            cost,
            in_out: format!("{}/{}", usage("input_tokens") + usage("cache_read_input_tokens") + usage("cache_creation_input_tokens"), usage("output_tokens")),
            wall: started.elapsed().as_secs_f64(),
            models: models.join(" "),
        });
    }
    eprintln!("\n{:<10} | {:<52} | {:>8} | {:>14} | {:>6} | output tokens by model", "case", "sub-agents (calls · tokens · time)", "cost $", "in/out tokens", "wall s");
    for r in &rows {
        eprintln!("{:<10} | {:<52} | {:>8.4} | {:>14} | {:>6.1} | {}", r.case, r.subs, r.cost, r.in_out, r.wall, r.models);
    }
    for name in &skipped {
        eprintln!("{name:<10} | skipped: the budget of ${budget:.2} was spent");
    }
    eprintln!("spent ${spent:.4} of ${budget:.2}; one run each, so the model's own variation is in every number\n");
    assert!(!rows.is_empty());
}
