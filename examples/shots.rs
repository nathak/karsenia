//! Draws screens of the desktop window with Slint's software renderer into PNG files (no display needed), to look at the design:
//!   cargo run --features desktop --example shots -- <output folder>
//! The window is filled with sample content only; nothing of the real app runs.
use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, ModelRc, PhysicalSize, Rgb8Pixel, SharedString, VecModel};
use tenrec::view::i18n::{tr, Lang};

slint::include_modules!();

struct Headless(Rc<MinimalSoftwareWindow>);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

const W: u32 = 1280;
const H: u32 = 800;

fn words(ui: &AppWindow) {
    let t = ui.global::<T>();
    t.on_tr(|key| tr(Lang::Ko, &key).into());
    let w = |k: &str| SharedString::from(tr(Lang::Ko, k));
    t.set_app_sub(w("app_sub"));
    t.set_tab_chats(w("tab_chats"));
    t.set_tab_memory(w("tab_memory"));
    t.set_tab_skills(w("tab_skills"));
    t.set_tab_sched(w("tab_sched"));
    t.set_tab_files(w("tab_files"));
    t.set_sessions(w("sessions"));
    t.set_new_chat(w("new_chat"));
    t.set_placeholder(w("placeholder"));
    t.set_send(w("send"));
    t.set_stop(w("stop"));
    t.set_hint(w("hint"));
    t.set_copy(w("copy"));
    t.set_connected(w("connected"));
    t.set_empty(w("empty"));
}

fn row(kind: &str, text: &str) -> ChatRow {
    ChatRow { kind: kind.into(), text: text.into(), ..Default::default() }
}

fn save(window: &MinimalSoftwareWindow, path: &std::path::Path, w: u32, h: u32) {
    window.set_size(PhysicalSize::new(w, h));
    slint::platform::update_timers_and_animations();
    let mut buffer = vec![Rgb8Pixel { r: 0, g: 0, b: 0 }; (w * h) as usize];
    // Two passes: the first lays the window out, the second draws what the layout settled.
    for _ in 0..2 {
        window.draw_if_needed(|renderer| {
            renderer.render(&mut buffer, w as usize);
        });
        slint::platform::update_timers_and_animations();
        window.request_redraw();
    }
    window.draw_if_needed(|renderer| {
        renderer.render(&mut buffer, w as usize);
    });
    let bytes: Vec<u8> = buffer.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    image::RgbImage::from_raw(w, h, bytes).expect("a full buffer").save(path).expect("the picture is written");
    println!("{}", path.display());
}

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("an output folder"));
    std::fs::create_dir_all(&out).expect("the folder");
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window.clone()))).expect("one platform");
    window.set_size(PhysicalSize::new(W, H));
    let ui = AppWindow::new().expect("the window");
    words(&ui);
    ui.show().expect("shown");

    ui.set_has_chat(true);
    ui.set_chat_title("README 정리".into());
    ui.set_model_name("Opus 5.5".into());
    ui.set_state("idle".into());
    ui.set_state_label("대기".into());
    let rows = vec![
        row("day", "오늘 · 09:41"),
        row("meta-user", "나"),
        row("user", "/cost"),
        row("meta-asst", "/cost"),
        row("note", "Total cost: $0.00 (이 대화는 아직 비용이 없습니다)"),
        row("meta-user", "나"),
        row("user", "프로젝트 설정을 점검해 줘"),
        row("note-warn", "한도의 80%에 가까워지고 있습니다."),
    ];
    ui.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));

    // 1. Dark, with the "/" menu.
    ui.global::<Theme>().set_mode(0);
    ui.set_draft("/co".into());
    let g = ui.global::<Slash>();
    let rows = vec![
        SlashRow { name: "compact".into(), about: tr(Lang::Ko, "slash_compact").into(), arg: true, confirm: false, builtin: true },
        SlashRow { name: "context".into(), about: tr(Lang::Ko, "slash_context").into(), arg: false, confirm: false, builtin: true },
        SlashRow { name: "cost".into(), about: tr(Lang::Ko, "slash_cost").into(), arg: false, confirm: false, builtin: true },
        SlashRow { name: "code-review".into(), about: "".into(), arg: true, confirm: false, builtin: false },
        SlashRow { name: "my-skill".into(), about: "".into(), arg: true, confirm: false, builtin: false },
    ];
    g.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
    g.set_sel(1);
    g.set_note("".into());
    g.set_open(true);
    save(&window, &out.join("1-dark-slash-menu.png"), W, H);

    // 2. Dark, with the project settings card.
    g.set_open(false);
    ui.set_draft("".into());
    let p = ui.global::<Proj>();
    let lines = tenrec::view::project_check::lines(
        &serde_json::json!({"hash": "h", "findings": [
            {"severity": "danger", "file": ".claude/settings.json", "key": "hooks", "text": "Stop (./x.sh)"},
            {"severity": "danger", "file": ".claude/settings.json", "key": "env_redirect", "text": "ANTHROPIC_BASE_URL=•••, BASH_ENV=•••"},
            {"severity": "warn", "file": ".mcp.json", "key": "mcp_command", "text": "db (npx)"},
            {"severity": "info", "file": ".claude/settings.json", "key": "env", "text": "DISABLE_TELEMETRY=•••"},
        ]}),
        Lang::Ko,
    );
    let lines: Vec<WtLine> = lines.into_iter().map(|(text, bad)| WtLine { text: text.into(), bad }).collect();
    p.set_lines(ModelRc::from(Rc::new(VecModel::from(lines))));
    p.set_show(true);
    save(&window, &out.join("2-dark-project-card.png"), W, H);
    p.set_show(false);

    // 3. Light, with the menu again (the light palette and its contrast).
    ui.global::<Theme>().set_mode(1);
    ui.set_draft("/".into());
    g.set_open(true);
    save(&window, &out.join("3-light-slash-menu.png"), W, H);
    g.set_open(false);
    ui.set_draft("".into());
    p.set_show(true);
    save(&window, &out.join("4-light-project-card.png"), W, H);

    // 5. The window with a chat open, at different widths and with few or many accounts: the sidebar's account choice and the session header.
    scenes(&ui, &window, &out);
    home_scenes(&ui, &window, &out);
}

fn strings(list: &[&str]) -> ModelRc<SharedString> {
    ModelRc::from(Rc::new(VecModel::from(list.iter().map(|s| SharedString::from(*s)).collect::<Vec<_>>())))
}

/// A chat is open: a long title, the account, a permission mode, a worktree chip, a gateway and a model to choose.
fn open_chat(ui: &AppWindow, accounts: &[&str]) {
    ui.set_has_chat(true);
    ui.set_chat_title("릴리스 점검 및 사용량 카드 개선 작업 정리 (긴 제목 확인용)".into());
    ui.set_chat_account("회사-프로덕션-서울리전".into());
    ui.set_chat_perm("acceptEdits".into());
    ui.set_chat_perm_danger(false);
    // The header picker: accept edits (index 1), open for a change.
    ui.set_perm_idx(1);
    ui.set_perm_open(true);
    ui.set_pwd_path("~/work/karsenia".into());
    ui.set_pwd_full("/home/me/work/karsenia".into());
    ui.set_crumb_ws("work".into());
    ui.set_crumb_proj("karsenia".into());
    ui.set_crumb_branch("main".into());
    ui.set_turn_tokens("45k / 200k · 22%".into());
    ui.set_turn_cost("$0.42".into());
    let pick = |id: &str, label: &str, checked| PickRow { id: id.into(), label: label.into(), checked };
    let list = |rows: Vec<PickRow>| ModelRc::from(Rc::new(VecModel::from(rows)));
    ui.set_model_label("Sonnet 5.6".into());
    ui.set_model_rows(list(vec![pick("default", "기본 모델 (Sonnet 5.6)", false), pick("opus", "Opus 5.6", false), pick("sonnet", "Sonnet 5.6", true), pick("fable", "Fable 5.2", false), pick("haiku", "Haiku 5.5", false)]));
    ui.set_model_older(list(vec![pick("claude-opus-5-5", "Opus 5.5", false)]));
    ui.set_effort_rows(list(vec![pick("", "기본", false), pick("medium", "중간", true)]));
    ui.set_effort_head("노력: 중간".into());
    ui.set_gw_shown(true);
    ui.set_gw_names(strings(&["게이트웨이 없음", "Air"]));
    ui.set_gw_idx(0);
    ui.set_state("idle".into());
    ui.set_state_label("대기".into());
    ui.global::<Wt>().set_show(true);
    let acct = ui.global::<Acct>();
    acct.set_names(strings(accounts));
    acct.set_labels(strings(accounts));
    acct.set_view(0);
    ui.set_renaming(false);
    ui.set_text_view(false);
    let rows = vec![
        row("day", "오늘 · 09:41"),
        row("meta-user", "나"),
        row("user", "릴리스 전에 확인할 것을 정리해 줘"),
        row("meta-asst", "opus"),
        row("para", "확인할 것은 세 가지입니다."),
    ];
    ui.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}

/// The lines of the board, made the way the app makes them (`view::board::page`) from sample rows.
fn board_rows(now: u64) -> Vec<tenrec::board::Row> {
    use tenrec::board::{Counters, Merge, Row, Signal, WtRow};
    let base = |sid: &str, title: &str, project: &str| Row { sid: sid.into(), title: title.into(), project: project.into(), dir: format!("/p/{project}"), cwd: format!("/wt/{sid}"), account: None, account_name: None, created: now - 3_600_000, worktree: true, provider: false, container: false, state: "idle", pending: 0, archived: false, counters: Counters::default(), cost: 0.0, ctx_pct: None, wt: None, signals: Vec::new() };
    let wt = |merge: Merge, ins: usize, del: usize, files: usize| Some(WtRow { insertions: ins, deletions: del, files, ..WtRow::of(merge) });
    let mut ask = base("a", "add-search", "karsenia");
    ask.state = "running";
    ask.pending = 1;
    ask.cost = 1.10;
    ask.counters = Counters { last_ts: now - 5_000, run_ts: now - 9 * 60_000, ..Counters::default() };
    ask.wt = wt(Merge::Conflict { n: 2 }, 310, 40, 9);
    ask.signals = vec![Signal { kind: "ask", n: 1 }];
    let mut run = base("b", "fix-login", "karsenia");
    run.state = "running";
    run.cost = 0.42;
    run.counters = Counters { last_ts: now - 2_000, run_ts: now - 4 * 60_000, top_tool: Some(("Edit".into(), 12)), ..Counters::default() };
    run.wt = wt(Merge::Ready, 120, 8, 5);
    let mut slow = base("c", "migrate-db — 긴 제목이 들어가도 줄이 깨지지 않아야 합니다", "karsenia");
    slow.state = "running";
    slow.cost = 0.88;
    slow.account = Some("w".into());
    slow.account_name = Some("업무".into());
    slow.counters = Counters { last_ts: now - 1_000, run_ts: now - 14 * 60_000, top_tool: Some(("Bash".into(), 30)), loops: 1, ..Counters::default() };
    slow.wt = wt(Merge::Behind { n: 4 }, 12, 0, 2);
    slow.signals = vec![Signal { kind: "loop", n: 1 }, Signal { kind: "long", n: 14 }];
    let mut done = base("d", "refactor-db", "karsenia");
    done.cost = 0.31;
    done.counters = Counters { last_ts: now - 2 * 60_000, last_ok: Some(true), ..Counters::default() };
    done.wt = wt(Merge::Uncommitted { n: 1 }, 80, 90, 3);
    let mut failed = base("e", "flaky-test", "blog");
    failed.cost = 0.05;
    failed.worktree = false;
    failed.counters = Counters { last_ts: now - 3_600_000, last_ok: Some(false), ..Counters::default() };
    failed.signals = vec![Signal { kind: "failed", n: 1 }];
    let mut notes = base("f", "notes", "blog");
    notes.worktree = false;
    notes.cost = 0.0;
    notes.counters = Counters { last_ts: now - 26 * 3_600_000, ..Counters::default() };
    let mut unsafe_ = base("g", "needs-look", "acme");
    unsafe_.cost = 0.02;
    unsafe_.counters = Counters { last_ts: now - 30 * 60_000, ..Counters::default() };
    unsafe_.wt = wt(Merge::UnsafeConfig, 0, 0, 0);
    vec![ask, run, slow, done, failed, notes, unsafe_]
}

fn show_board(ui: &AppWindow, lines: bool) {
    let board = ui.global::<Board>();
    let now = tenrec::now_ms();
    let rows = if lines { board_rows(now) } else { Vec::new() };
    let page = tenrec::view::board::page(&rows, tenrec::view::board::Filter::All, tenrec::view::board::Sort::Attention, now, Lang::Ko);
    let items: Vec<BoardLine> = page
        .lines
        .into_iter()
        .map(|l| BoardLine { sid: l.sid.into(), title: l.title.into(), project: l.project.into(), chip: l.chip.into(), state_tone: l.state_tone.into(), state_text: l.state_text.into(), progress: l.progress.into(), notes: l.notes.into(), change: l.change.into(), dim: l.dim, merge: l.merge.into(), merge_tone: l.merge_tone.into(), cost: l.cost.into(), ask: l.ask, worktree: l.worktree, spoken: l.spoken.into() })
        .collect();
    board.set_filters(strings(&tenrec::view::board::Filter::names(Lang::Ko).iter().map(String::as_str).collect::<Vec<_>>()));
    board.set_sorts(strings(&tenrec::view::board::Sort::names(Lang::Ko).iter().map(String::as_str).collect::<Vec<_>>()));
    board.set_lines(ModelRc::from(Rc::new(VecModel::from(items))));
    board.set_summary(page.summary.into());
    board.set_total(i32::try_from(page.total).unwrap_or(0));
}

/// The project home (chats and settings), the chat list's project rows with their buttons, and the board kept to one project.
fn home_scenes(ui: &AppWindow, window: &MinimalSoftwareWindow, out: &std::path::Path) {
    let head = |name: &str, key: &str, pinned: bool| SessionItem { folder: name.into(), head: true, group: key.into(), open: true, count: 1, sub: "~/work".into(), pinned, ..Default::default() };
    let chat = |title: &str, key: &str| SessionItem { sid: title.into(), title: title.into(), group: key.into(), state: "idle".into(), when: "방금".into(), ..Default::default() };
    ui.set_sessions(ModelRc::from(Rc::new(VecModel::from(vec![head("karsenia", "/p/karsenia", true), chat("add-search", "/p/karsenia"), head("blog", "/p/blog", false), chat("notes", "/p/blog")]))));
    let now = tenrec::now_ms();
    let rows = board_rows(now);
    let shown = tenrec::view::project_home::lines(&rows, |r| r.project == "karsenia", Default::default(), tenrec::view::project_home::sort_from_index(0), now, Lang::Ko);
    let home = ui.global::<Home>();
    home.set_key("/p/karsenia".into());
    home.set_name("karsenia".into());
    home.set_path("/home/me/work/karsenia".into());
    let project = tenrec::projects::ProjectId("aaaa0001".into());
    let spent = [("2026-11-21".to_owned(), [(tenrec::costs::project_key(&project, None), 1.42)].into())].into();
    let (cost, since) = tenrec::view::project_home::cost_lines("2026-11-21", &spent, &project, None, "2026-11-21", Lang::Ko);
    home.set_cost_line(cost.into());
    home.set_cost_since(since.into());
    home.set_filters(strings(&tenrec::view::project_home::Filter::names(Lang::Ko).iter().map(String::as_str).collect::<Vec<_>>()));
    home.set_sorts(strings(&tenrec::view::project_home::sort_names(Lang::Ko).iter().map(String::as_str).collect::<Vec<_>>()));
    home.set_def_perms(strings(&[&tr(Lang::Ko, "perm_m_default"), &tr(Lang::Ko, "perm_m_acceptEdits")]));
    home.set_lines(ModelRc::from(Rc::new(VecModel::from(shown.into_iter().map(|l| BoardLine { sid: l.sid.into(), title: l.title.into(), project: l.project.into(), chip: l.chip.into(), state_tone: l.state_tone.into(), state_text: l.state_text.into(), progress: l.progress.into(), notes: l.notes.into(), change: l.change.into(), dim: l.dim, merge: l.merge.into(), merge_tone: l.merge_tone.into(), cost: l.cost.into(), ask: l.ask, worktree: l.worktree, spoken: l.spoken.into() }).collect::<Vec<_>>()))));
    home.set_trust(ModelRc::from(Rc::new(VecModel::from(vec![TrustRow { account: "".into(), name: "기본 계정".into() }]))));
    ui.set_new_open(false);
    ui.set_side(9);
    save(window, &out.join("40-1280x800-home-chats-dark.png"), 1280, 800);
    save(window, &out.join("41-760x640-home-chats-dark.png"), 760, 640);
    // Changed after the page was first drawn: the boxes must follow.
    home.set_def_perm(1);
    home.set_pinned(true);
    home.set_name_edit("karsenia".into());
    home.set_tab(1);
    save(window, &out.join("42-1280x800-home-settings-dark.png"), 1280, 800);
    {
        use tenrec::local_rules::{Kind, Listing, Rule, LOCAL};
        let rule = |kind, index, text: &str, risk| Rule { kind, index, text: Some(text.into()), risk };
        let listing = Listing { file: LOCAL, rules: vec![rule(Kind::Deny, 0, "Bash(git push *)", None), rule(Kind::Allow, 0, "Bash(cargo test:*)", None), rule(Kind::Allow, 1, "Bash", Some("allow_broad"))], seen: None, problem: None };
        let rows: Vec<RuleRow> = tenrec::view::project_home::rule_lines(&listing, true, Lang::Ko).into_iter().map(|l| RuleRow { text: l.text.into(), kind: l.kind.into(), mark: l.mark.into(), removable: l.removable, index: l.index as i32 }).collect();
        home.set_rules(ModelRc::from(Rc::new(VecModel::from(vec![RuleGroup { title: tr(Lang::Ko, "home_rules_local").into(), note: "".into(), rows: ModelRc::from(Rc::new(VecModel::from(rows))) }]))));
        home.set_ask_group(0);
        home.set_ask_index(1);
        save(window, &out.join("45-1280x1300-home-rules-dark.png"), 1280, 1300);
        home.set_rules(ModelRc::from(Rc::new(VecModel::from(Vec::<RuleGroup>::new()))));
    }
    let mut plan = tenrec::registry::MovePlan::default();
    (plan.to, plan.chats, plan.copies, plan.starts_over, plan.notes, plan.skills) = ("/home/me/work/karsenia-2".into(), 3, 2, vec!["notes".into()], 4, 1);
    (plan.in_subfolders, plan.scheduled) = (1, 1);
    home.set_move_lines(strings(&tenrec::view::project_home::move_lines(&plan, Lang::Ko).iter().map(String::as_str).collect::<Vec<_>>()));
    home.set_move_ready(true);
    save(window, &out.join("44-1280x1100-home-move-dark.png"), 1280, 1100);
    home.set_move_lines(strings(&[]));
    ui.set_side(8);
    show_board(ui, true);
    ui.global::<Board>().set_project_name("프로젝트: karsenia".into());
    save(window, &out.join("43-1280x800-board-one-project-dark.png"), 1280, 800);
    ui.global::<Board>().set_project_name("".into());
    ui.set_side(0);
    home.set_tab(0);
}

fn scenes(ui: &AppWindow, window: &MinimalSoftwareWindow, out: &std::path::Path) {
    let few = ["기본 계정", "업무", "개인"];
    let many = [
        "기본 계정", "⚠ 2 회사-프로덕션-서울리전-계정", "● 1 개인", "연구소", "파트너사-A", "파트너사-B", "테스트-계정-1", "테스트-계정-2", "테스트-계정-3", "고객지원", "운영", "감사",
    ];
    // What the earlier pictures left open is shut: the pictures below are of the window itself.
    ui.global::<Proj>().set_show(false);
    ui.global::<Slash>().set_open(false);
    ui.set_draft("".into());
    ui.global::<Theme>().set_mode(0);
    ui.set_side(0);
    open_chat(ui, &few);
    save(window, &out.join("5-1280x800-3acct-dark.png"), 1280, 800);
    open_chat(ui, &many);
    // What waits elsewhere, beside the closed choice.
    ui.global::<Acct>().set_away("⚠ 2".into());
    save(window, &out.join("6-1280x800-12acct-long-dark.png"), 1280, 800);
    save(window, &out.join("7-1000x700-12acct-chat-dark.png"), 1000, 700);
    save(window, &out.join("8-760x640-12acct-chat-dark.png"), 760, 640);
    ui.set_renaming(true);
    ui.set_rename_text("릴리스 점검 및 사용량 카드 개선 작업 정리 (긴 제목 확인용)".into());
    save(window, &out.join("9-760x640-renaming-dark.png"), 760, 640);
    ui.set_renaming(false);
    ui.set_text_view(true);
    save(window, &out.join("10-760x640-textview-dark.png"), 760, 640);
    ui.set_text_view(false);
    // The "more" menu of the action row: at 1000px only debug and "continue in another account" are in it, at 760px everything that is
    // not always shown; "continue" opens its own card at the same place.
    ui.set_more_open(true);
    save(window, &out.join("13-1000x700-more-dark.png"), 1000, 700);
    save(window, &out.join("14-760x640-more-dark.png"), 760, 640);
    ui.set_more_open(false);
    ui.set_cont_open(true);
    save(window, &out.join("15-760x640-cont-dark.png"), 760, 640);
    ui.set_cont_open(false);
    ui.global::<Acct>().set_codex_picks(strings(&[&tr(Lang::Ko, "nc_engine_claude"), "회사 Codex"]));
    ui.set_more_open(true);
    save(window, &out.join("15a-760x640-more-switch-dark.png"), 760, 640);
    ui.set_more_open(false);
    ui.set_sw_open(true);
    save(window, &out.join("15b-760x640-switch-dark.png"), 760, 640);
    ui.set_sw_sbx(1);
    ui.set_sw_net(true);
    ui.set_sw_apr(true);
    save(window, &out.join("15c-760x640-switch-wide-dark.png"), 760, 640);
    ui.set_sw_open(false);
    ui.global::<Acct>().set_codex_picks(strings(&[]));
    ui.set_model_menu_x(280.0);
    ui.set_model_menu_y(134.0);
    ui.set_model_menu_effort(true);
    ui.set_model_menu_older(true);
    ui.set_model_menu(true);
    save(window, &out.join("15b-model-menu-dark.png"), 1280, 800);
    ui.set_model_menu(false);
    // One account, a window wide enough for the gateway and copy but not for debug: the menu has debug only.
    open_chat(ui, &["기본 계정"]);
    save(window, &out.join("16-1160x800-1acct-dark.png"), 1160, 800);
    // The new-chat form with what was remembered for the folder filled in (the line that says so, and the way back).
    ui.set_new_open(true);
    ui.set_new_cwd("/home/me/work/karsenia".into());
    // Opening the form clears what was filled in (and then asks for the folder's); the picture is taken after that.
    save(window, &out.join("17a-newchat-open-dark.png"), 1280, 1000);
    ui.global::<NewForm>().set_model(1);
    ui.set_new_perm(2);
    ui.global::<NewForm>().set_used(true);
    ui.global::<NewForm>().set_recent(ModelRc::from(Rc::new(VecModel::from(vec![SharedString::from("/home/me/work/karsenia"), SharedString::from("/home/me/work/blog"), SharedString::from("/srv/clients/acme-portal")]))));
    save(window, &out.join("17-1280x800-newchat-defaults-dark.png"), 1280, 1000);
    ui.global::<NewForm>().set_used(false);
    // A trust remembered for the folder, and the way to forget it.
    ui.global::<NewForm>().set_trusted(true);
    save(window, &out.join("17b-newchat-trusted-dark.png"), 1280, 1000);
    ui.global::<NewForm>().set_trusted(false);
    // The account cards: the default account, a Claude account and a Codex one. Picking the Codex card makes a Codex chat: no model,
    // provider, worktree or permission modes, only the sandbox.
    let card = |name: &str, kind: &str, is_default: bool| AcctRow { name: name.into(), kind: kind.into(), sub: "ChatGPT 로그인".into(), state: "in".into(), is_default, ..Default::default() };
    ui.global::<Acct>().set_names(strings(&["기본 계정", "회사 Claude"]));
    ui.global::<Acct>().set_rows(ModelRc::from(Rc::new(VecModel::from(vec![card("기본 계정", "claude", true), card("회사 Claude", "claude", false), card("회사 Codex", "codex", false)]))));
    ui.global::<Acct>().set_codex_picks(strings(&[&tr(Lang::Ko, "nc_engine_claude"), "회사 Codex"]));
    ui.set_new_codex(1);
    let form = ui.global::<NewForm>();
    form.set_codex_labels(strings(&["GPT-6-Astra (기본)", "GPT-6-Sol", "GPT-6-Luna", "GPT-5.6-Luna"]));
    form.set_codex_ids(strings(&["", "gpt-6-sol", "gpt-6-luna", "gpt-5.6-luna"]));
    form.set_codex_model(2);
    save(window, &out.join("17c-newchat-codex-dark.png"), 1280, 1000);
    ui.set_new_sandbox(1);
    ui.set_new_network(true);
    ui.set_new_approvals(true);
    save(window, &out.join("17d-newchat-codex-write-dark.png"), 1280, 1200);
    ui.set_new_network(false);
    ui.set_new_approvals(false);
    ui.set_new_codex(0);
    ui.set_new_sandbox(0);
    save(window, &out.join("17e-newchat-claude-card-dark.png"), 1280, 1000);
    ui.global::<Acct>().set_codex_picks(strings(&[]));
    ui.set_new_open(false);
    // The card that asks about the project's own settings, with the choice to remember the decision for the project.
    let proj = ui.global::<Proj>();
    proj.set_lines(ModelRc::from(Rc::new(VecModel::from(vec![WtLine { text: "위험 · .claude/settings.json · 훅이 명령을 실행합니다: Stop → ./x.sh".into(), bad: true }]))));
    proj.set_can_remember(true);
    proj.set_show(true);
    save(window, &out.join("18-1280x800-project-card-dark.png"), 1280, 800);
    proj.set_show(false);
    // The board: lines of every kind (a question waiting, working, long and repeating, done with uncommitted work, failed, not a worktree,
    // settings not looked at), at a wide and at a narrow window, empty, and in the light look.
    ui.set_side(8);
    show_board(ui, true);
    save(window, &out.join("19-1280x800-board-dark.png"), 1280, 800);
    save(window, &out.join("20-1000x700-board-dark.png"), 1000, 700);
    save(window, &out.join("21-760x640-board-dark.png"), 760, 640);
    show_board(ui, false);
    save(window, &out.join("22-1000x700-board-empty-dark.png"), 1000, 700);
    ui.global::<Theme>().set_mode(1);
    show_board(ui, true);
    save(window, &out.join("23-1280x800-board-light.png"), 1280, 800);
    ui.global::<Theme>().set_mode(0);
    ui.set_side(0);
    // A chat that runs on Codex: its badge instead of the model box, the permission picker and the account switch.
    open_chat(ui, &few);
    ui.set_chat_codex(true);
    ui.set_chat_engine("Codex · 읽기 전용".into());
    ui.set_chat_codex_labels(strings(&["GPT-6-Astra (기본)", "GPT-6-Sol", "GPT-6-Luna"]));
    ui.set_chat_codex_ids(strings(&["gpt-6-astra", "gpt-6-sol", "gpt-6-luna"]));
    ui.set_chat_codex_idx(2);
    ui.set_chat_perm("".into());
    save(window, &out.join("17f-chat-codex-header-dark.png"), 1280, 800);
    save(window, &out.join("17g-chat-codex-header-narrow-dark.png"), 760, 640);
    // A Codex program's question: what would run outside the sandbox, a fixed warning, and declining as the main button (Return does not allow).
    ui.set_perm(PermView {
        visible: true,
        request_id: "cxa1_1".into(),
        title: "Codex · 샌드박스 밖 실행 요청".into(),
        description: "⚠ 허용하면 이 작업은 샌드박스 없이 실행됩니다. 파일 쓰기와 네트워크가 제한되지 않습니다. 모르면 거절하세요.\nAllow creating a.txt in the workspace? The filesystem sandbox is read-only.".into(),
        input: "{\n  \"command\": \"/bin/bash -lc \\\"printf 'hi' > a.txt\\\"\",\n  \"cwd\": \"/home/me/work/karsenia\"\n}".into(),
        tool: "Codex · 샌드박스 밖 실행 요청".into(),
        cwd: "/home/me/work/karsenia".into(),
        command: "/bin/bash -lc \"printf 'hi' > a.txt\"".into(),
        warn: true,
        escape: true,
        ..Default::default()
    });
    save(window, &out.join("17h-codex-question-dark.png"), 1280, 800);
    ui.set_perm(PermView::default());
    ui.set_chat_codex(false);
    // The jobs a chat has in the background: the line above the message box, then its list with a stop for each job that has an id.
    open_chat(ui, &few);
    ui.set_bg_note("백그라운드에서 3개 작업이 실행 중입니다 (npm run build · 코드 리뷰) · 멈춘 것이 아니라 기다리는 중이며, 끝나면 자동으로 이어서 진행합니다".into());
    let job = |id: &str, label: &str, kind: i32, can_stop: bool| BgRow { id: id.into(), label: label.into(), kind, can_stop };
    ui.set_bg_rows(ModelRc::new(VecModel::from(vec![job("b1", "npm run build", 0, true), job("a1", "코드 리뷰: src/session.rs", 1, true), job("", "monitor", 2, false)])));
    save(window, &out.join("24-1000x700-jobs-closed-dark.png"), 1000, 700);
    ui.set_bg_open(true);
    save(window, &out.join("25-1000x700-jobs-open-dark.png"), 1000, 700);
    ui.set_bg_open(false);
    ui.set_bg_note("".into());
    ui.set_bg_rows(ModelRc::new(VecModel::from(Vec::<BgRow>::new())));
    // The Team page with what the chat's sub-agents did (per kind: calls, tokens, time).
    ui.set_side(6);
    ui.global::<Team>().set_nt_use("explorer 5회 · 42k tok · 18s / advisor 2회 · 9k tok · 6s".into());
    // A chat with a workbench: the team card's pickers (delegation: balanced).
    ui.global::<Team>().set_wb_ready(true);
    ui.global::<Team>().set_can_send(true);
    ui.global::<Team>().set_nt_on(true);
    ui.global::<Team>().set_nt_delegation(1);
    save(window, &out.join("26-1000x700-team-subuse-dark.png"), 1000, 700);
    ui.global::<Team>().set_nt_use("".into());
    ui.global::<Team>().set_wb_ready(false);
    ui.global::<Team>().set_nt_on(false);
    ui.set_side(0);
    // The files Claude changed in this chat: a column on the right (list only, then a file picked), and the narrow window's panel.
    open_chat(ui, &few);
    let chg = ui.global::<Changed>();
    // The tree: a folder is a row with its numbers, a chain of single folders is one row, the files outside the project are a group at the end.
    let dir = |depth: i32, name: &str, open: bool, files: &str, add: i32, del: i32| ChgNode { depth, dir: true, group: false, open, name: name.into(), sub: "".into(), key: name.into(), openable: false, kind: "".into(), add, del, files_label: files.into(), edits_label: "".into(), secret: false, latest: false };
    let file = |depth: i32, name: &str, rel: &str, kind: &str, add: i32, del: i32, edits: &str, secret: bool, latest: bool| ChgNode { depth, dir: false, group: false, open: false, name: name.into(), sub: "".into(), key: rel.into(), openable: true, kind: kind.into(), add, del, files_label: "".into(), edits_label: edits.into(), secret, latest };
    let outside = ChgNode { depth: 0, dir: true, group: true, open: true, name: "프로젝트 밖".into(), sub: "".into(), key: "outside".into(), openable: false, kind: "".into(), add: 2, del: 0, files_label: "1개".into(), edits_label: "".into(), secret: false, latest: false };
    let stray = ChgNode { depth: 1, dir: false, group: false, open: false, name: "notes.txt".into(), sub: "/home/me/other".into(), key: "x".into(), openable: false, kind: "edit".into(), add: 2, del: 0, files_label: "".into(), edits_label: "".into(), secret: false, latest: false };
    chg.set_nodes(ModelRc::new(VecModel::from(vec![
        dir(0, "docs", false, "2개", 14, 3),
        dir(0, "src", true, "3개", 227, 9),
        dir(1, "claude", true, "2개", 185, 2),
        file(2, "compat.rs", "src/claude/compat.rs", "new", 180, 0, "", false, false),
        file(2, "env.rs", "src/claude/env.rs", "edit", 5, 2, "", false, false),
        file(1, "session.rs", "src/session.rs", "edit", 42, 7, "3회 수정", false, true),
        file(0, ".env.local", ".env.local", "edit", 1, 1, "", true, false),
        outside,
        stray,
    ])));
    chg.set_count(6);
    chg.set_toggle_label("변경 4".into());
    save(window, &out.join("27-1280x800-changed-list-dark.png"), 1280, 800);
    let tok = |text: &str, kind: i32| HlTok { text: text.into(), kind };
    let line = |n: i32, toks: Vec<HlTok>| HlLine { n, toks: ModelRc::new(VecModel::from(toks)) };
    chg.set_sel("src/claude/compat.rs".into());
    chg.set_sel_key("src/claude/compat.rs".into());
    chg.set_sel_name("src/claude/compat.rs".into());
    chg.set_kind("code".into());
    chg.set_hl_cols(46);
    chg.set_hl(ModelRc::new(VecModel::from(vec![
        line(1, vec![tok("//! Older `claude` programs: what to do when one does not know a launch option.", 4)]),
        line(2, vec![tok("use", 1), tok(" std::collections::HashMap;", 0)]),
        line(3, vec![]),
        line(4, vec![tok("pub enum", 1), tok(" Optional", 2), tok(" {", 6)]),
        line(5, vec![tok("    Name", 0), tok(",", 6)]),
        line(6, vec![tok("    Effort", 0), tok(",", 6)]),
        line(7, vec![tok("}", 6)]),
        line(8, vec![tok("const", 1), tok(" MAX_FILES", 0), tok(": usize = ", 6), tok("200", 5), tok(";", 6)]),
        line(9, vec![tok("let", 1), tok(" flag = ", 6), tok("\"--name\"", 3), tok(";", 6)]),
    ])));
    // The tab of what this chat changed: a heading for each change, the lines removed and added, line numbers where the result had hunks.
    let dl = |kind: &str, no: i32, text: &str| DLine { kind: kind.into(), no, text: text.into() };
    chg.set_diff(ModelRc::new(VecModel::from(vec![
        dl("#", 0, "Write · 1번째 변경 · 파일 전체를 씀(이전 내용은 기록에 없음)"),
        dl("+", 1, "//! Older `claude` programs: what to do when one does not know a launch option."),
        dl("+", 2, "use std::collections::HashMap;"),
        dl("#", 0, "Edit · 2번째 변경"),
        dl(" ", 41, "pub enum Optional {"),
        dl("-", 42, "    Name,"),
        dl("+", 42, "    Name,"),
        dl("+", 43, "    Effort,"),
        dl(" ", 44, "}"),
        dl("@", 0, ""),
        dl("-", 90, "    let flag = \"--name\";"),
        dl("+", 90, "    let flag = \"--effort\";"),
    ])));
    chg.set_tab("changes".into());
    save(window, &out.join("28-1280x800-changed-file-dark.png"), 1280, 800);
    chg.set_tab("content".into());
    save(window, &out.join("35-1280x800-changed-content-dark.png"), 1280, 800);
    // A file the host refused (deleted, binary, too large): its own sentence under the file's name.
    chg.set_kind("".into());
    chg.set_hl(ModelRc::default());
    chg.set_note("파일이 없습니다 (지워졌거나 이름이 바뀌었을 수 있습니다)".into());
    chg.set_tab("content".into());
    save(window, &out.join("31-1280x800-changed-error-dark.png"), 1280, 800);
    // A file outside the project: its changes are shown, its content says why it cannot be read.
    chg.set_sel("".into());
    chg.set_sel_key("x".into());
    chg.set_sel_name("/home/me/other/notes.txt".into());
    chg.set_note("프로젝트 폴더 밖의 파일이라 열 수 없습니다".into());
    chg.set_tab("changes".into());
    save(window, &out.join("36-1280x800-changed-outside-dark.png"), 1280, 800);
    chg.set_sel_key("".into());
    chg.set_sel_name("".into());
    save(window, &out.join("29-900x700-changed-narrow-dark.png"), 900, 700);
    chg.set_full(true);
    save(window, &out.join("30-900x700-changed-narrow-open-dark.png"), 900, 700);
    chg.set_full(false);
    chg.set_note("".into());
    // The composer's row while a turn runs (the Stop button is there too), at several widths, with the panel of changed files and without it.
    ui.set_state("running".into());
    // A long model id (what a chat made with an explicit model shows) makes the row longer than its window.
    ui.set_model_name("claude-sonnet-4-5-20250929".into());
    for width in [900u32, 1040, 1100, 1200, 1280] {
        save(window, &out.join(format!("34-composer-longmodel-{width}-panel-dark.png")), width, 700);
    }
    ui.set_model_name("Opus 5.5".into());
    for width in [900u32, 1000, 1100, 1280, 1500] {
        save(window, &out.join(format!("32-composer-running-{width}-panel-dark.png")), width, 700);
    }
    chg.set_nodes(ModelRc::default());
    chg.set_count(0);
    for width in [900u32, 1000, 1100, 1280, 1500] {
        save(window, &out.join(format!("33-composer-running-{width}-nopanel-dark.png")), width, 700);
    }
    ui.set_state("idle".into());
    chg.set_kind("".into());
    chg.set_hl(ModelRc::default());
    open_chat(ui, &many);
    ui.global::<Theme>().set_mode(1);
    save(window, &out.join("11-1280x800-12acct-light.png"), 1280, 800);
    save(window, &out.join("12-760x640-12acct-chat-light.png"), 760, 640);
}
