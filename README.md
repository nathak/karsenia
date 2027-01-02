<p align="center">
  <img src="assets/icon-256.png" alt="Karsenia app icon" width="128" height="128">
</p>

# Karsenia

**English** · [한국어](#한국어)

A desktop-style host for [Claude Code](https://claude.com/claude-code). A Rust core runs the `claude` CLI headless
(`--input-format stream-json --output-format stream-json`) and gives it a chat window of its own: a native desktop app
(Slint, no browser, no network listener unless you switch on the local live view) or a local web page. It adds what a terminal does not show at a glance: permission
cards that wait for you, several accounts kept apart, usage and cost, notes and skills, git-worktree chats, and one board that
shows every chat at once.

<p align="center"><img src="docs/images/board-en.webp" alt="Karsenia's board: one line for every chat of every account (demo project, made-up data)" width="860"></p>

> Status: early (v0.1.13). The Linux test suite is large; Windows runs part of it in CI (not the desktop window) and macOS has no automated tests; the macOS app is experimental. Expect rough edges.

**Contents:** [Download](#download) · [First run](#first-run) · [A tour of the desktop app](#a-tour-of-the-desktop-app) ·
[What it does](#what-it-does) · [Settings and data](#settings-and-data) · [Build and run](#build-and-run) ·
[Tests, CI and releases](#tests-ci-and-releases) · [Troubleshooting](#troubleshooting) · [Security](#security) ·
[Repository map](#repository-map) · [Versions](#versions) · [License](#license)

## Download

**[Releases](https://github.com/nathak/karsenia/releases/latest)** has one zip per platform and a `.sha256` file next to each:

| Platform | File | State |
|---|---|---|
| Windows 10/11, x86-64 | `karsenia-desktop-<version>-windows-x86_64.zip` | tried by hand on Windows; no automated test there |
| macOS 11+, Apple silicon and Intel (universal) | `karsenia-desktop-<version>-macos-universal.zip` (from 0.1.4) | **experimental, built by CI** |
| Linux | build from source (below) | what the tests run on |

Check the zip against its `.sha256` file (`sha256sum -c`, or `shasum -a 256 -c` on a Mac) before you unpack it. The 0.1.0 release was
published before the rename and is named `tenrec-desktop-0.1.0-…`. From 0.1.3 on the zips are built by GitHub Actions from the
release's tag (`.github/workflows/release.yml`; the Linux tests run first), not on a personal machine.

**Needs `claude` (Claude Code) installed and logged in.** The app runs it; it does not replace it.

**Windows.** Unzip, double-click `karsenia-desktop.exe`. The `.exe` is **not signed**: Windows SmartScreen or a company security product may
warn about an unknown program. `sign-windows.ps1` in the zip signs it on your own PC with a self-signed certificate; that makes the file
tamper-evident, but it does not make a security product trust it. Do not try to get around a company's security product: ask its
administrator to allow the file.

**macOS (experimental).** Unzip, move `Karsenia.app` to Applications, open it. The app is not signed by an Apple developer and not notarized (it carries
only an ad-hoc signature), so macOS says it cannot check it: on your own Mac, right-click → Open → Open, or System Settings → Privacy &
Security → "Open Anyway". On a company-managed Mac ask the administrator. A program opened from Finder does not get your shell's `PATH`, so the
app looks for `claude` in the usual places (`~/.local/bin`, `~/.claude/local`, `~/.npm-global/bin`, `~/.bun/bin`, `~/.volta/bin`,
`/opt/homebrew/bin`, `/usr/local/bin`); if yours is elsewhere, set `TENREC_CLAUDE=/full/path/to/claude` and start the app from that terminal.
Not on macOS: notifications and the tray icon. `READ-ME-FIRST.txt` in the zip repeats this.

**Code signing.** The Windows program is **not signed**. An application to SignPath Foundation (free code signing for open source) was rejected and no further application is planned.
Check a download against its `.sha256` file. See [CODE_SIGNING.md](CODE_SIGNING.md) for how releases are built.

**Removing it.** Nothing is installed: delete the unzipped folder (Windows) or `Karsenia.app` (macOS). Your chats and settings stay in the data folder
(`~/.local/share/tenrec`, `%USERPROFILE%\.local\share\tenrec` on Windows); delete that folder too if you want them gone. Worktrees of chats are in `~/tenrec-worktrees`
(or your `worktree_root`) with branches `tenrec/<id>` in your projects; clean them up from the chat before you delete the data.

## First run

1. Install Claude Code and log in once in a terminal (`claude`), so that the program has a login.
2. Start the app. Pick **New chat**, choose a project folder, optionally a model, an account and a permission mode, and start.
3. Send a message. When Claude wants to run a tool that needs your permission, a card waits for your click (nothing is allowed on its own).
4. Only one app runs per data folder: quit an older build from its tray icon first.

The window follows the system theme or the one you pick in Settings; the interface is in Korean or English (Settings → language).

## A tour of the desktop app

The sidebar has the account choice, the pages, the search box and the chat list. Pages are reached with `Alt+1` … `Alt+8` (or `Ctrl+1` … `Ctrl+8`),
the sidebar, or the command palette (`Ctrl+K`). `Ctrl+=`, `Ctrl+-`, `Ctrl+0` zoom the whole window.

| Page | Key | What it is for |
|---|---|---|
| Chats | `1` | the open chat; the header shows the title, status, cost and tokens, with a **more** (`⋯`) menu for what a narrow window leaves out (archive, rename, text view, debug, continue in another account, delete) |
| Memory | `2` | notes of the project and of you; Claude proposes, you approve |
| Skills | `3` | skills with a risk report and version history |
| Schedule | `4` | scheduled tasks; **Settings** (language, look, zoom, budgets, providers, the automatic-notes switches, About) is the other tab of the same page, from the button at the bottom of the sidebar; accounts are managed on the **Accounts** page (the button at the top of the window) |
| Files | `5` | the project's file tree and editor |
| Team | `6` | the chat's workbench: goal, constraints, done conditions, guard level, team mode with sub-agents, the live view |
| VHDB | `7` | what the VHDB plug-in left in the project (read only) |
| **Board** | `8` | **one line for every chat of every account** (see below) |

**The board** shows, for each chat: its state (a question waits, working, done, ended, failed), progress (the tool it used most this turn and how
long it has worked, or how long ago it stopped), the changes of a worktree chat (`+inserted −deleted (files)`), whether it can be merged
(ready, behind n, conflict n, uncommitted n, blocked, git settings changed …), its cost, and signs worth a look: the same call repeated,
many files edited, calls a guard held, work longer than 10 minutes, a failed last turn, a nearly full context window. Filter by waiting, working, blocked or
signs; order by need, recent activity, cost or name. The board only shows: a click goes to the chat, nothing there approves, merges or removes.
Worktrees are looked at through the same checks as the chat's **병합 점검** button, a few at a time and only while the page is open
([design](docs/design/board.md)).

## What it does

### Chats

Each chat is one `claude` process that keeps its conversation across turns. The window shows streaming text, tool cards with their input and result, thinking lines, tables and code blocks, and the cost and token count of the chat. Several chats run side by side; the sidebar groups them by project folder.

![Chat window with a streamed answer and tool cards (demo project, made-up data)](docs/images/chat-en.webp)

*A chat in the demo project `demo-shop`: tool cards, a file edit shown as a diff, the header with state, cost and tokens. Made-up data.*

- **Tool cards.** Header line with the tool, a one-line summary, `+N −M` for edits and a state (running, done, error, or held by a guard). Click to open: edits show a diff (up to 120 lines), other tools show input and result. Sub-agents appear as indented cards under their parent card. Three or more tool and thinking steps in a row are folded into one "work" line.
- **Writing.** `Enter` sends, `Shift+Enter` adds a line. Attach files with the attach button or paste an image with `Ctrl+V`: up to 10 attachments per message, 25 MB per file; images and PDFs go to the model as such, small text files are inlined, other files are saved in a folder the app makes for the chat. Drag and drop is not supported. While Claude works the send button becomes **Stop**; stopping does not undo what was already done.
- **Reading.** Code blocks longer than 30 lines show 12 and fold open. A link click copies the address instead of opening it. **View as text** shows the whole conversation as one block you can select and copy (a snapshot; beyond 200,000 characters the beginning is left out).
- **Waiting and restarts.** While background commands or background sub-agents run, the chat shows "waiting" with their number and continues when they finish. After a restart the chat is rebuilt from its log; the next message resumes the earlier conversation (`--resume`). If Claude Code no longer has the conversation, the chat says so and the next message starts a new one.
- **Header and the more (`⋯`) menu.** Model box (changes the model between turns, same as `/model name`), rename (up to 60 characters), view as text, debug, copy all, continue in another account, delete, and **Archive** (put a chat away instead of deleting it; archived chats show only when you open the archive, or while they are working or waiting). A narrow window moves some of these into the `⋯` menu. A chat with a worktree that is not cleaned up cannot be deleted.

[manual: Chat screen](docs/wiki/03-Chat-Screen.md) · [manual: New chat](docs/wiki/02-New-Chat.md)

### Permissions that stay yours

The host starts `claude` with `--permission-prompt-tool stdio`. When Claude Code asks whether a tool may run, the window shows a card and waits for you.

![Permission card showing a command, the files it touches and the buttons (demo project, made-up data)](docs/images/permission-en.webp)

*A permission card for a shell command in the demo project. Made-up data.*

- The card shows the command or the tool input in full, the tool, the working folder, the files it would change or read, the stated purpose, and a red warning for tools that can change files or run commands. Invisible and direction-changing characters are written out (for example `<U+202E>`) instead of being hidden.
- **Deny** (with an optional reason that is passed to Claude) or **Allow once**. `Esc` denies, `Enter` allows once (not while you type in the reason box).
- If Claude Code proposed permission rules, two more buttons can appear: **Allow for this run** (while that `claude` process lives) and **Always allow in this project** (Claude Code writes the rule into the project's `.claude/settings.local.json`; the desktop app can remove it under the project’s home → Settings). The app never makes up rules; rules containing `*` are marked.
- No timeout and no automatic allow. An answer is bound to the request shown, and only the first answer counts. If you close the app, a pending request is cleaned up as cancelled when you reopen.
- Order of decision: Claude Code's own settings (allow and deny rules, permission mode, hooks) decide first, as in a terminal, so open only projects you would run `claude` in. Then a **guard** hook of the app (built into the desktop app's workbench) reads each tool call before it runs and blocks, asks or lets it through. It never allows on its own. By default it blocks things such as `git push --force`, `git reset --hard`, `rm -r` and anything touching the app's own data folder, and asks about secret files, `curl … | sh`, CI and git-hook files. The guard level (**high**, **medium** (default), **low**, **off**, and a **Pause** button) is set on the Team page. It is a safety net for workflows, not a sandbox.
- The permission mode (default, accept edits, plan, auto, don't ask, bypass) is chosen when the chat is created and cannot be changed later. Bypass asks for an extra confirmation and is never remembered.

[manual: Permissions and project check](docs/wiki/04-Permissions-and-Project-Check.md)

### Project check and project trust

Before a normal chat starts `claude` in a project, the host reads exactly three files of that project: `.claude/settings.json`, `.claude/settings.local.json` and `.mcp.json` (files larger than 256 KiB and symbolic links are not read or followed). If they contain something that can run commands, redirect the connection or widen permissions, the desktop app stops the message and shows a card.

![New chat form with the project folder, recent projects and the remembered settings line (demo project, made-up data)](docs/images/newchat-en.webp)

*The new-chat form for `~/projects/demo-shop`; the line under the card says that the settings were filled in from the last chat. Made-up data.*

- Findings are graded **Danger** (hooks, environment variables that change address, login or what runs, credential helpers, unlimited command rules, `bypassPermissions`/`dontAsk` as default mode, auto-approved MCP servers, project-enabled plug-ins), **Warning** (wider edit or fetch rules, unknown environment variables, extra folders, unreadable files) and **Note**. A card appears only when something is Danger or Warning. Values are not shown, only names, events and the first word of commands (`NAME=•••`).
- Three choices: **Trust as it is** (this chat only, for exactly the settings shown), **Start without the project's settings** (the chat reads only your own user settings; the project's `CLAUDE.md` and `.claude` do not apply; not possible once `claude` is already running in that chat), or **Later** (nothing is recorded; your message returns to the input box). After deciding, send the message again; it is not resent for you.
- **Remember for this project** stores the trust per account and project folder in `project_trust.json` (hashes only). New chats skip the card only if the dangerous parts are still byte-for-byte the same; if they changed, the app asks again. It is not offered when a file is a link, too large or unreadable, and worktree chats always ask. Declined questions are never remembered. The new-chat form shows when trust is remembered and has **Forget**.
- Not checked: the contents of scripts that a hook calls, `CLAUDE.md`, skills, parent folders. Provider and container chats do not read the project's settings at all. The web page does not show the card; it shows the reason as text and the decision has to be made in the desktop app. The check lowers risk; it is not a sandbox.

[manual: Permissions and project check](docs/wiki/04-Permissions-and-Project-Check.md)

### The new-chat form that remembers

**New chat** needs one thing: the project folder (type it, **Browse…**, or click one of up to 8 **Recent projects**). Everything else is optional: chat name, model, account, permission mode, a separate worktree, and, if you have defined providers, the provider.

- When you pick a folder, the form fills in what you used last in that project: model, permission mode, account and the worktree choice. Fields you already touched are not overwritten. A line says "Filled in from the last chat in this project." with **Use defaults** to undo it.
- It never remembers **bypass permissions**, and it does not remember anything for provider or container chats. Up to 200 projects are kept in `project_defaults.json` (mode `0600`, no secrets).
- If the form filled itself in less than 0.7 seconds before you pressed **Start chat**, the first press only shows a notice, so you can see what was filled in.
- On **Start chat** the folder must be an absolute path to an existing folder, and not the file system root or your home folder itself. The first message normally starts `claude`.
- **Import an existing Claude Code session…** opens the import panel for sessions made in the terminal (see "Memory, skills and search").
- The trust line and **Forget** button of the previous section are on this form.

[manual: New chat](docs/wiki/02-New-Chat.md)

### The board (parallel agents at a glance)

The **Board** page (`Alt+8`) is one line per chat of every account, whichever account the sidebar shows, so a question waiting in another account is not missed. It is read only: a click or `Enter` opens that chat; nothing is approved, merged or removed there.

![Board with one line per chat: state, progress, changes, merge state and cost (demo project, made-up data)](docs/images/board-en.webp)

*The board with several chats of the demo project, some waiting for an answer, some in worktrees. Made-up data.*

- Columns: **State** (Ended, Asks n, Running, Failed, Done), **Chat**, **Progress** (the tool used most this turn and the time worked, or how long ago it stopped), **Changes** (`+inserted −deleted (files)`, worktree chats only), **Merge** (Ready, Ready · behind n, Conflict n, Uncommitted n, Blocked, No changes, Cleaned up, git settings changed, Needs a look, Check failed) and **Cost**. The summary line counts running, waiting and mergeable chats and the total cost (estimate).
- Signs worth a look, shown under the chat title: same call repeated (5 times in a row), n files edited (every 20), calls held by a guard, long run (10 minutes or more), last turn failed, context at 85 % or more.
- Filter: All, Waiting, Running, Blocked, Signals. Order: Attention (default), Recent, Cost, Name. `↑` `↓` select a line, `Enter` opens it.
- Worktree lines use the same checks as **Check merge** in the chat, at most 3 at a time, only while the page is open and not covered by the new-chat form; the board refreshes about every 1.5 seconds. It shows no prompts or tool input.
- Not there: a web version of the board, per-account limit bars, comparing two chats, handing one task to several worktrees. Costs are estimates. Not tried on Windows or macOS.

[manual: Board](docs/wiki/17-Board.md) · [design](docs/design/board.md)

### Chats in their own git worktree

Tick **Start in an isolated worktree (new git branch)** in the new-chat form and the chat works in its own copy of the project: a git worktree with a new branch `tenrec/<id>` created from the project's current commit. Several chats can then edit in parallel without overwriting each other.

- Needs a git project on a branch with at least one commit. The folder is `<worktree root>/<project>-<hash>/<id>`; the root is `worktree_root` in `<data>/settings.json`, otherwise `~/tenrec-worktrees`. Uncommitted changes and ignored files such as `.env` do not come along. Not combinable with a container.
- The **worktree** chip in the chat header opens a card with three buttons. **Check merge** only reads: commits ahead, files and lines changed, how far the original branch moved, uncommitted files, whether the original folder is on the right branch, and files that would conflict. **Merge** joins exactly the commit that was checked into the original branch as a merge commit (no push, no fetch); if either branch moved since the check, it refuses and checks again; a conflict aborts and leaves the original as it was. Your own git hooks do not run for this commit. **Clean up** removes the worktree with `git worktree remove`; the chat stays readable; the branch is deleted automatically only if all its commits are already in the base branch, otherwise it asks.
- The project's git settings that can run programs are fingerprinted. If they change after the chat was made, the app runs nothing and shows what changed until you press **Accept these settings**.
- Not done: push, pull requests, merging several chats at once. Worktrees pile up in the original repository until cleaned up; clean them from the chat before deleting the data folder. Not tried on macOS; on Windows used by hand only.

[manual: Worktrees](docs/wiki/18-Worktrees.md)

### Accounts

An account is one Claude Code login together with its own settings folder, notes, skills, history index and usage limits. Use it to keep, for example, **Personal** and **Work** apart. The default account is the login `claude` already uses (`~/.claude`); you can add up to 8 more (Claude and Codex together).

![Accounts page with the default account and a second account with usage limits (demo project, made-up data)](docs/images/accounts-en.webp)

*The accounts page with two accounts, Personal and Work, and their usage lines. Made-up data.*

1. Open **Accounts** at the top of the window, pick Claude or Codex, type a name (1 to 40 characters), press **Add**.
2. Log in yourself: the account card shows the command to run in your own terminal (for Claude `CLAUDE_CONFIG_DIR=<folder> claude auth login`). On Windows **Open login window** starts it for you. The app never reads or stores the token.
3. Pick the account in the single select box at the top of the sidebar. It decides which chats, notes, skills, search results and usage numbers you see and which account a new chat gets. Badges show how many chats of the other accounts wait for you (`⚠`) or work (`●`).

- A chat belongs to the account it was made in. **Continue in another account** (more menu) copies the Claude session file into the other account's folder and opens a new chat there; it is refused while a turn runs or for provider, container and worktree chats.
- Codex accounts: login status, logout and delete, and (in the desktop window) chats that run on `codex` alone, never `claude`; the sandbox is read-only or workspace-write and the network is off unless you allow it, all chosen when the chat is made. The model is picked from the list `codex` gives for the account (when the chat is made, and in the chat header between turns). No notes, skills, limits, attachments, or web form for making them.
- Scheduled tasks always run on the default account. The auto-notes and skill-suggestion switches are shared by all accounts.
- This separates use; it is not isolation. Anything that runs as your user can read every account folder, and all accounts share the project folder with its `CLAUDE.md` and settings.

[manual: Accounts](docs/wiki/05-Accounts.md)

### Usage, cost and budgets

The usage chip in the top bar (for example `5 hours 85%`) opens the usage card of the account you are looking at.

![Usage card with 5-hour and weekly limits, costs and budgets (demo project, made-up data)](docs/images/usage-en.webp)

*The usage card: limit windows, cost today, in 7 days and this month, and the budget lines. Made-up data.*

- **Limits.** The 5-hour window, the weekly window and per-model weekly windows, each with a bar and the time until reset. The values come from what a running `claude` reports at the end of each turn, so they are as fresh as the last turn run in this app. **Refresh** runs `claude -p /usage` once per account (not more than once a minute); that command makes no model call and costs no tokens. A window past its reset time shows "unknown" instead of the old percentage. Chat headers show tokens and context use, which changes colour at 70, 80 and 90 %.
- **Cost.** Today, last 7 days, this month: estimates from the price table of Claude Code. On a subscription they are the same usage priced as API calls, not a bill. Totals are stored per day and key in `costs.json` (100 days), without conversation text. Cost of provider chats is recorded separately and counts only toward the budget.
- **Budgets.** **Settings → Cost budget** takes a daily and a monthly amount in US dollars (above 0, up to 100000; empty means none), counted over all accounts and providers. The card line turns orange at 80 % and red at 100 %, and a notice is shown once per day or month when a budget is reached. A budget only informs: it does not stop or block a chat.

[manual: Usage, cost and budgets](docs/wiki/07-Usage-Cost-Budgets.md)

### Providers and gateways

A **model provider** is an Anthropic-compatible address plus the key to send there (up to 20). Choose it in the new-chat form (**Provider**) to send that chat to a company proxy, a gateway or a compatible server on your own machine. The app does not call the API itself; it starts that chat's `claude` with the address and key in its environment.

- Add one in **Settings → Model providers**: name, address (`https://`; plain `http://` only for `localhost`, `127.0.0.1` or `[::1]`), how the key is sent (**Bearer**, **x-api-key**, **Headers only**, **Account login**), the key, an optional default model, names to use for opus, sonnet and haiku, and up to 8 request-header lines where `{key}` marks where the key goes. The key is stored in `providers.json` (mode `0600`), is never shown again and is masked in chats when it appears as one piece.
- A provider chat is bound to its provider for life. It does not read the project's Claude Code settings, gets no notes, skills or history search, is left out of the history index, and is not counted in the Anthropic limits. The provider is a third party: it sees the whole conversation, including files Claude read and command output. Permission cards are the only defence there, so read them.
- A **gateway** is a provider whose key mode is **Account login**. It belongs to one account and can be switched on and off in the chat header. The login token of that account is sent to the address you gave; use only addresses you trust. Switching one on asks for confirmation.
- Optional, experimental: run a provider chat in a `docker` or `podman` container (absolute path to the runtime and an image you pulled yourself, set at the bottom of the providers card). It has only been tested against a stand-in runner, never with a real docker or podman. It is not available on Windows, and it is refused for `localhost` providers and for Account-login gateways.

[manual: Providers and gateways](docs/wiki/06-Providers-and-Gateways.md)

### Memory, skills and search

All three are kept per account, and none of them reaches provider or gateway chats.

- **Memory.** Notes of at most 300 characters about a project or about you. When a chat's `claude` process starts, up to 20 approved notes (2 KB) are handed to it as background facts, not as instructions. Notes come from you (**Add** on the Memory page), from Claude (`memory_save`, which passes the permission card each time) or from auto-save (off by default; a small `haiku` run reads only your own messages sent after you turned it on; at most 40 runs a day). Notes about you, and notes that look like commands, wait for your approval. Text that looks like a key or token is refused. Deleted notes can be restored for 7 days. A running chat does not see new notes until its process restarts.
- **Skills.** A skill is a `SKILL.md` procedure for Claude. The app never switches one on by itself: a skill starts as a proposal (button on the chat, or automatic suggestion, off by default, after a long tool-heavy turn), gets a risk report made by the app, and works only after you read it and approve. Problems that must be fixed block approval; warnings need a tick. Versions are kept (last 5) with rollback, and deleted skills can be restored for 7 days. Skills reach a chat as a throw-away plug-in folder named `tenrec`.
- **Search.** The search box in the sidebar ("Search every chat") finds words in all chats of the account you are viewing: your messages, Claude's answers, tool names with a short summary, and the first 2 KB of each tool result. It matches text, not meaning, up to 8 words that must all occur. The index (`index.sqlite`) is a cache that is rebuilt from the chat logs if it is lost; it holds chat text in plain form, so mind it when you back up the data folder. Thinking lines, images and sub-agent messages are not indexed.
- **Import.** **CLI sessions** (or **Import an existing Claude Code session…** in the new-chat form) lists sessions made in a terminal; importing opens a new chat that continues the session with `--resume`. The last 400 events (up to 4 MB) are copied only to be shown; the original file is not touched. Imported messages are not used for auto-notes or skill suggestions, are not counted on the board, and their earlier cost is not added to your totals.

[manual: Memory](docs/wiki/09-Memory.md) · [Skills](docs/wiki/10-Skills.md) · [Search and import](docs/wiki/11-Search-and-Import.md)

### Scheduled tasks

A scheduled task runs a prompt with `claude -p` at a set time without you watching. It is read only, and there are two kinds that cannot be mixed: **Read files** (`Read`, `Grep`, `Glob` inside one project folder) and **Web** (`WebFetch` only for the sites you list, 1 to 20 host names, plus `WebSearch`). There is no file editing, no `Bash` and no sub-agent.

1. Open the **Schedule** page (`Alt+4`) and switch on **Run scheduled tasks (only while the app is open)**. It is off by default.
2. Fill in the form: name, instruction (up to 4000 characters; each run starts with no earlier context), kind, folder or sites, when (daily at a time on chosen weekdays, or every 15 minutes to 31 days), model (`sonnet`, `haiku` or `opus`), max turns (1 to 50, default 20), max cost per run ($0.01 to $5, default $0.5) and time limit (30 s to 30 min, default 10 min). **Run now** works even when the switch is off.
3. Read the result in the recent runs list. A result is only shown; nothing is saved to notes, skills or search, and web results are marked as possibly containing outside text.

- Runs happen only while the app is open. A time that passed while the app was off or the computer asleep is logged as missed, not caught up. Runs go one at a time, at most 20 a day, up to 30 tasks. Runs ignore the user's and the project's Claude Code settings, hooks and `CLAUDE.md`, and load no plug-ins, MCP servers or skills.
- There is no account choice in the form; scheduled runs use the default login. No "run once" kind exists. Because the clock is checked every 30 seconds, a run can start up to about 30 seconds late.

[manual: Schedule](docs/wiki/12-Schedule.md)

### Files and editor

The **Files** page (`Alt+5`) shows the project folder of the open chat, one folder at a time, with an editor for text files.

![Files page with the project tree and a Markdown file open (demo project, made-up data)](docs/images/files-en.webp)

*The files page of the demo project: tree on the left, a file in the editor. Made-up data.*

- Open a file from the tree. Markdown is rendered and common source files are syntax-coloured in the view mode; switch to edit mode to change the text. `Ctrl+S` saves (written through a temporary file and renamed). Text files up to 256 KB open in the desktop window, UTF-8 only; a file with mixed line endings opens read-only.
- If a file you have open changed on disk (Claude finishes a turn, or another program), it is reloaded when you have not edited it; if you have, saving asks before overwriting, so your edit is not lost silently.
- New file, new folder, rename and delete are in each entry's menu. Delete moves the entry to `.tenrec-trash` inside the project (with an Undo for 10 seconds and a Restore); it stays on disk and chats of the project can read it, so use permanent delete for anything sensitive. Saving or deleting in places a later chat reads or runs (`.claude/`, `.mcp.json`, `CLAUDE.md`, `.env`, git hooks and similar) asks first; `.git` is refused.
- Paths outside the project, the app's data folder, your home folder itself and credential folders such as `~/.ssh` are refused. Copying and drag and drop do not exist.
- A terminal drawer is off by default; it needs the environment variable `TENREC_TERMINAL=1` at start, works only on Linux and macOS code paths (never on Windows), is not available in container chats, and is not a sandbox.
- The pane on the right shows the chat's worktree card and the project's working folders when the window is at least 900 px wide.

[manual: Files](docs/wiki/13-Files.md)

### Team page and workbench

The **Team** page (the **SmartWorkbench** item in the sidebar, `Alt+6`) holds the settings of the open chat. It is built into the desktop app (the SmartWorkbench plug-in is switched off in its chats).

![Team page with team mode, contract, pins and guard settings (demo project, made-up data)](docs/images/team-en.webp)

*The team page for a chat of the demo project: team mode, live view card, contract and guard. Made-up data.*

- **Team mode** lets the chat's main model use two read-only helpers: an *explorer* (search and read; default model `haiku`) and an *advisor* (design before a big change and a final check before saying it is done; default `opus`). Each helper's model and effort can be set; press **Apply**. A helper makes its own calls, so an expensive model there costs on every call.
- **Contract:** a goal (required), constraints, non-goals and done conditions, plus **pins** (notes or file excerpts). Once **Lock**ed, the contract is added to every message as a block only the model sees; the chat log shows only what you wrote. Done conditions carry a label (manual, test, build, typecheck, lint, ci), but the app does not run tests or builds and does not mark a condition as met; only you do. An option can hold back the first stop of a turn while a locked condition is unmet; it costs one more model turn each time.
- **Guard level** (off, low, medium, high) and **Pause** control the permission guard described above. A project's `.claude/smartworkbench.json` can add rules; it can only make the guard stricter.
- The contract and pins are requests to the model, which may ignore them; what actually blocks a call is the guard.

[manual: Team and workbench](docs/wiki/14-Team-Workbench.md)

### Live view

The live view is a read-only web page on this computer that shows what the chats do: a tab per chat, eight metric tiles (calls per minute, latency, blocked and errors, open questions, context, tokens, cost), and a timeline of turns and tool calls with risk and guard marks.

![Live view with metric tiles and a timeline of tool calls (demo project, made-up data)](docs/images/live-en.webp)

*The live view of a chat in the demo project, opened in a browser. Made-up data.*

1. Open the Team page and press **Start** on the **Live view** card (or run `tenrec --live` from the web-server build).
2. Press **Open in browser** or **Copy address**. On a shared computer use the copy button: the address, which holds the token, is otherwise passed to the system's opener as an argument.
3. Press **Stop** (or quit the app) to close it.

- It listens on `127.0.0.1` only, from port 4317 upward, with a token in the part of the address after `#`. Users of the same computer can still reach the port, so keep the address to yourself. Nothing is written to disk.
- Text is sent masked (keys, tokens, `Authorization` headers) and cut to 2000 characters, but prompts and commands stay visible. Calls on secret files are sent without input or output. A switch cuts prompts to 120 characters for screen sharing.
- Read only: no way to send a message, answer a permission or read files. On connecting it sends the latest 2000 entries of a chat.
- The desktop app opens no network port unless you start this.

[manual: Live view](docs/wiki/15-Live-View.md)

### Commands and the "/" menu

Type `/` in the composer (desktop app), or press the **Commands** button, to open a menu. It lists six built-in commands and then the skills and plug-in commands of that chat.

- `/compact` (summarise the conversation; fills `/compact ` so you can add an instruction), `/context`, `/cost`, `/usage`, `/model` (fills `/model `; `/model haiku` changes the model, handled by the app), `/clear` (asks for confirmation first).
- Use `↑` `↓`, `Tab` or `Enter` to pick, `Esc` to close. At most 7 lines show at a time.
- A command is sent on its own, so Claude Code runs it itself; the workbench contract block is not attached to it. Skill and plug-in commands appear only after the first message of the chat, because Claude Code reports them then. Terminal-only commands such as `config`, `doctor` and `login` are left out.
- The menu does not open while Claude is working. The web page has no menu, but you can type the commands.
- The command palette (`Ctrl+K`) is something else: it goes to pages, starts a new chat, opens Settings, sets the theme and turns notifications on or off.

[manual: Shortcuts and commands](docs/wiki/20-Shortcuts-and-Commands.md)

### Notifications and the tray

Notices tell you when a chat needs you while you are not looking: a permission waits, a turn that took 15 seconds or more ended, `claude` stopped with an error, or a cost budget was reached. They cover all accounts. The text is fixed; it never contains a chat title, command, file or answer.

- **Windows:** a balloon from the tray icon; closing the window hides it to the tray and the app keeps running. Click the icon or the balloon to bring the window back. **Quit** in the tray menu ends the app and asks first if a file has unsaved edits.
- **Linux:** `notify-send` (shown for 8 seconds; nothing happens if it is not installed). No tray icon; closing the window ends the app. Because the app cannot tell if its window is in front, it assumes it is, so no notice comes for the chat that is open.
- **macOS:** no notifications and no tray icon.
- Switch notices on or off with **Turn notifications on / off** in the command palette (`Ctrl+K`); they are on by default. One notice at a time, at least 5 seconds apart, the most urgent first. Nothing is sent for the chat you are looking at while the window is in front.
- Only one app runs per data folder; a second start refuses (on Windows it brings the first window forward).

[manual: Notifications and tray](docs/wiki/08-Notifications-and-Tray.md)

### Interface (languages, themes, zoom, palette, shortcuts)

- **Language:** Korean or English, chosen in **Settings** (applies after a restart). Without a choice it follows the system language: Korean if it starts with `ko`, otherwise English.
- **Theme:** Dark (default), Light or System (System follows the operating system's setting at the time the app starts). Changes at once.
- **Zoom:** the whole window scales from 80 % to 160 % in 10 % steps; `Ctrl+=` (or `Ctrl++`), `Ctrl+-`, `Ctrl+0`, or the − and + buttons in Settings. The value is remembered. The minimum window width is 760 px.
- **Pages:** `Alt+1` to `Alt+8` (or `Ctrl+1` to `Ctrl+8`): Chats, Memory, Skills, Schedule, Files, Team, VHDB, Board. Settings and the new-chat form have no number.
- **Command palette:** `Ctrl+K`, then type part of a name: go to a page, start a new chat, open Settings, theme dark/light/system, notifications on/off (and, if the terminal is on, open the terminal). It sends nothing to a chat.
- **Other keys:** `Enter` sends, `Shift+Enter` new line, `Esc` denies on a permission card, `Ctrl+S` saves a file, `↑` `↓` `Enter` on the board. Settings are stored in `desktop.json` and `settings.json` in the data folder.

[manual: Settings](docs/wiki/19-Settings.md) · [Shortcuts and commands](docs/wiki/20-Shortcuts-and-Commands.md)

### Desktop, web page and platforms

The main program is the native desktop app (Slint): no browser, no network listener unless you start the live view. The second form is a local web page served by the `tenrec` program on `127.0.0.1` with a token; it is built from source with `cargo run` and is not in the release zips.

- **Web page.** Chats with streaming, tool cards, sub-agents, images and stop, plus five pages (Chats, Memory, Skills, Schedule, Files), accounts and providers. It has no Board, Team, VHDB or usage screens, no command palette or "/" menu, no notifications or tray, no project-check card (the reason is shown as text and the decision is made in the desktop app) and no CLI-session import. It checks `Host` and `Origin` and needs the token.
- **Windows 10/11 (x86-64).** Zip in Releases; tried by hand, no automated tests; not signed. Tray icon and balloon notices exist here. The terminal and containers are not available. The data folder must be inside the user profile.
- **macOS 11+ (universal).** Experimental: built and packaged by CI. No notifications and no tray icon; the app looks for `claude` in the usual places because Finder does not pass your shell's `PATH`.
- **Linux.** Built from source; this is what the test suite runs on. `notify-send` for notices; containers (experimental) and the terminal are possible there.
- The program needs `claude` (Claude Code) installed and logged in; it does not replace it. It is not a sandbox: treat it like a terminal.

[manual: Install and first run](docs/wiki/01-Install-and-First-Run.md) · [Web page](docs/wiki/21-Web-UI.md) · [Security](docs/wiki/23-Security.md)

The long design notes, behaviour details and known limits are in [docs/NOTES.md](docs/NOTES.md); the full user manual (Korean) starts at [docs/wiki/Home.md](docs/wiki/Home.md).

## Settings and data

| What | Where / how |
|---|---|
| Sessions, notes, settings, logs | `~/.local/share/tenrec` (`%USERPROFILE%\.local\share\tenrec` on Windows); `--data <folder>` or `TENREC_DATA` changes it |
| The `claude` program | found on `PATH` (and, on macOS, in the usual places); `--claude <path>` or `TENREC_CLAUDE` names it |
| Crash and error log of the desktop app | `<data>/logs/desktop.log` — send this file when something goes wrong |
| Worktrees of chats | `worktree_root` in `<data>/settings.json`, else `~/tenrec-worktrees` |
| Per-project form defaults and remembered trust | `<data>/project_defaults.json`, `<data>/project_trust.json` (mode `0600`) |

The app was called Tenrec before: the data folder, the `TENREC_*` variables, the web server program `tenrec`, the MCP name `tenrec` and the
`tenrec/<id>` worktree branches keep that name so that nothing already saved is lost.

## Build and run

Rust (stable; the releases are built with 1.98.1) is needed. The bundled SQLite is C, so a C compiler is needed as well. On Linux the desktop app links
fontconfig and freetype (`libfontconfig1-dev libfreetype-dev` on Debian and Ubuntu).

```sh
cargo run                                   # web UI: prints http://127.0.0.1:PORT/#t=TOKEN, open that address
cargo run -- --port 4311 --data ./data --claude /path/to/claude
cargo run --features desktop --bin karsenia-desktop     # native desktop app (Slint), on Linux, macOS or Windows
cargo test --features desktop                           # no model calls: a fake `claude` replays scenarios
```

**Windows from Linux** (what the releases do): the target `x86_64-pc-windows-gnu` with `zig cc` as the C compiler and the linker; the two small
scripts that stand in for mingw-w64 are in [`packaging/windows-build/`](packaging/windows-build/README.md), and
`packaging/make-windows-zip.sh` makes the zip.
**macOS** (on a Mac): `cargo build --release --features desktop --bin karsenia-desktop` for `aarch64-apple-darwin` and `x86_64-apple-darwin`, joined with `lipo`;
`packaging/make-macos-zip.sh` makes `Karsenia.app` (ad-hoc signature) and the zip.

## Tests, CI and releases

- `cargo test --features desktop --locked` (about 900 tests, real git in temporary folders, a fake `claude`), `node --test tests/ui.test.mjs` (the web page's pure helpers).
  `cargo run --features desktop --example shots -- <folder>` draws the desktop window's screens to PNG files with Slint's software renderer (no display needed).
- `.github/workflows/ci.yml` runs the Linux tests and a Windows compile check on every push and pull request.
- A release is a tag: set `version` in `Cargo.toml`, write `docs/release-notes/vX.Y.Z.md`, commit and push, then `git tag -a vX.Y.Z -m … && git push origin vX.Y.Z`.
  `.github/workflows/release.yml` then runs the tests, builds the Windows zip (and, through `macos-build.yml`, the macOS zip) on clean runners and publishes the
  release with the zips and their checksums. A macOS problem never stops the Windows release. Started by hand, the workflows only build.
  No signing key is used anywhere; the programs are not signed by a publisher.

## Troubleshooting

- **"claude not found" or chats do not start.** Check `claude --version` in a terminal. On Windows only `claude.exe` is used. On macOS see the paths above and `TENREC_CLAUDE`.
- **Windows SmartScreen or a security product blocks the file.** See Download; ask the administrator rather than working around the product.
- **macOS says the app cannot be checked.** Right-click → Open, or System Settings → Privacy & Security → Open Anyway.
- **"Karsenia is already running".** Only one app runs per data folder: use the window that is open, or quit the other one from its tray icon (or give this one `--data`).
- **Something broke.** Send `<data>/logs/desktop.log` (the app writes what it reports and any crash there).

## Security

Local only: the web server binds `127.0.0.1`, checks `Host` and `Origin`, and needs a token; the desktop app has no listener unless you switch on the live view (a read-only page on `127.0.0.1` with its own token).
The app can run commands through Claude Code, so treat it like a terminal. This is **not a sandbox**. Open only projects you
trust: a project's own `.claude/settings.json` (hooks, `env`) applies to a normal chat once you trust it. Before a normal chat
starts, the host checks three of the project's Claude Code settings files and asks first (the project check); this lowers the risk,
it is not a sandbox (CLAUDE.md, skills and parent folders are not checked). The app does not store a claude.ai login or
subscription token itself (the `claude` program keeps its own); a gateway set to use an account's login sends that login to the
address you gave it: use it only for an address you trust. Details and known limits: [docs/NOTES.md](docs/NOTES.md#security).

## Repository map

`src/` the Rust core (`claude/` the CLI protocol and process, `session.rs` one chat, `registry.rs` all chats, `worktree.rs`, `board.rs`, `server/` the local web server) ·
`src/bin/desktop/` the desktop app's glue, `slint/` its screens, `src/view/` what the screens show and say (pure, tested) · `ui/` the web page ·
`tests/`, `examples/` · `packaging/` zips, signing script, build scripts · `.github/workflows/` CI and releases ·
[`docs/NOTES.md`](docs/NOTES.md) design notes and known limits · [`docs/design/board.md`](docs/design/board.md) the board's design ·
[`docs/release-notes/`](docs/release-notes/) the notes of each release.

## Versions

- **0.1.13** — Desktop: **move a project’s folder** (move it yourself, then point the project at the new place), the project’s **estimated cost** on its home, **switch a chat between Claude and Codex** as a new chat with the earlier words, and **view and remove always-allow rules**. Not tried on Windows.
- **0.1.12** — Fixes the web page's artifact preview, which did not open in 0.1.11, and project names and pins missing after a fresh connect. **Markdown preview** on the web page (no script, no outside links). In the window, a **project home and settings** (the gear on a project): its chats with filters and sorting, name, pin, archive, new-chat defaults, remembered trust, and the board for that project. Not tried on Windows.
- **0.1.11** — **Artifact preview** on the web page: a `html`, `svg` or `mermaid` code block, or such a file written in a chat, is shown in a sandboxed frame with no network. The **model picker** of a Claude chat shows versioned names, a check on the current one, older models under "more", and the effort level, in the window and on the web page (run `claude update` to be offered newer models). The new-chat defaults are now kept with the project too. Not tried on Windows: the model picker and the preview.
- **0.1.10** — **Projects**: chats of one folder are grouped under a project (name, pin, fold) in the window and on the web page, and Codex chats are listed under every account. A permission window can apply every rule Claude suggests at once. A tool call refused while nobody was asked (for example by a background job) is now said in the chat. The board lists background jobs (a chat that only waits for them no longer reads as done). A closed tool card's preview opens it on click. Not tried on Windows: the sidebar, the permission window and the board changes.
- **0.1.9** — **Codex chats grow up**: live output of a running command, the reply and the reasoning summary as they come, a model and a reasoning-effort picker, picture attachments, an in-app question before anything runs outside the sandbox (decline is the main button; only a click allows; off unless chosen when the chat is made), a network option, and the same form, header pickers and approval card on the **web page**; a **dependency graph** of the project's source files (JS/TS, Python, Rust, Go, Java/Kotlin, C/C++): drawn on the web page (Files tab), listed in the window, copied as Mermaid, and asked for by Claude through a read-only `dependency_graph` tool. Not tried on Windows: Codex chats (model, effort, network, approvals, pictures) and the graph.
- **0.1.8** — chats that run on **Codex** (desktop: pick a Codex account's card in the new-chat form; read-only or workspace-write sandbox, no network; `claude` is never started for them; changed files show their lines); the permission mode of an open chat can be switched in the header between turns (never to or from "skip every check"); the wiki follows the current release. Not tried on Windows: Codex chats; no attachments, model choice or web form for Codex chats yet.
- **0.1.7** — a right panel of the files Claude changed in a chat (desktop; a click shows the file read-only); how much the team-mode helpers are used (lean, balanced, thorough); what the sub-agents did, per kind (calls, tokens, time), on the Team page and in the live view; Windows: Python output is asked for UTF-8 so Korean is not read as `�` (a Settings switch; not yet tried on Windows); internal clean-up (no behaviour change intended).
  **0.1.6** — the license is MIT again (0.1.5 alone was GPL-3.0-only); a stop button for each background job (desktop and web); sub-agent cards show their tokens and context size; sturdier chats (a call left open is closed, a refused model is given up, permission answers recorded only when delivered); older Claude Code programs (measured from 2.0.0) still start a chat.
  **0.1.5** — the license: GPL-3.0-only for this version alone (the source code is MIT again after it); third-party notices, `SECURITY.md`, `CONTRIBUTING.md`; the Windows program carries its name and version.
  **0.1.4** — the macOS app (experimental), built by CI. **0.1.3** — the board, per-project form defaults, archive, project trust, one account select box, a more
  menu in the chat header; the Windows zip built by GitHub Actions. (0.1.2 was never released.)
- **0.1.1** — the name Karsenia and a new icon; the "/" menu; the project check; usage and cost with budgets; provider headers and gateways.
- **0.1.0** — the first public build, published as Tenrec.

## License

**MIT** (see [LICENSE](LICENSE)) for Karsenia's own source code. The desktop app is built with [Slint](https://slint.dev), which is used here under its
Royalty-free Desktop License (the attribution it asks for is the "made with Slint" box in Settings → About); the third-party crates are under MIT, Apache-2.0 and
similar licenses (the list is in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)). Fonts (Pretendard, JetBrains Mono) are under the SIL Open Font License,
shipped as separate files; their texts are in `ui/vendor/`. The source of every release is this repository at the release's tag.
Version 0.1.5 alone was published as GPL-3.0-only (Slint under its GPLv3 option); that release stays as it was published, and the source code is MIT again after it.
Contributions are accepted under the MIT license (see [CONTRIBUTING.md](CONTRIBUTING.md)); security reports: [SECURITY.md](SECURITY.md).

---

<a id="한국어"></a>

# Karsenia (한국어)

[English](#karsenia) · **한국어**

[Claude Code](https://claude.com/claude-code)를 위한 데스크톱형 호스트입니다. Rust 코어가 `claude` CLI를 헤드리스
(`--input-format stream-json --output-format stream-json`)로 실행하고, 전용 채팅 화면을 제공합니다. 화면은 네이티브
데스크톱 앱(Slint, 브라우저 없음, 로컬 라이브 보기를 켜지 않으면 네트워크 수신 포트 없음)이거나 로컬 웹 페이지입니다. 터미널에서는 한눈에 보이지 않는 것을 더합니다:
사용자의 클릭을 기다리는 권한 카드, 따로 두는 여러 계정, 사용량과 비용, 메모와 스킬, git worktree 채팅, 모든 채팅을 한 화면에 모은 보드.

<p align="center"><img src="docs/images/board-ko.webp" alt="Karsenia 보드: 모든 계정의 채팅을 한 줄씩 (데모 프로젝트, 지어낸 데이터)" width="860"></p>

> 상태: 초기 단계(v0.1.13). 리눅스용 테스트는 많고, Windows는 CI에서 일부만(데스크톱 창 제외) 돌며, macOS는 자동 테스트가 없습니다. macOS 앱은 실험적입니다. 거친 부분이 있을 수 있습니다.

**목차:** [내려받기](#내려받기) · [처음 실행](#처음-실행) · [데스크톱 앱 둘러보기](#데스크톱-앱-둘러보기) · [기능](#기능) ·
[설정과 데이터](#설정과-데이터) · [빌드와 실행](#빌드와-실행) · [테스트, CI, 릴리스](#테스트-ci-릴리스) · [문제 해결](#문제-해결) ·
[보안](#보안) · [저장소 구성](#저장소-구성) · [버전](#버전) · [라이선스](#라이선스)

## 내려받기

**[Releases](https://github.com/nathak/karsenia/releases/latest)**에 플랫폼마다 zip 하나와 옆에 `.sha256` 파일이 있습니다.

| 플랫폼 | 파일 | 상태 |
|---|---|---|
| Windows 10/11, x86-64 | `karsenia-desktop-<버전>-windows-x86_64.zip` | Windows에서 손으로 확인, 자동 테스트 없음 |
| macOS 11 이상, Apple 실리콘과 Intel(유니버설) | `karsenia-desktop-<버전>-macos-universal.zip`(0.1.4부터) | **실험적, CI가 빌드** |
| Linux | 소스에서 빌드(아래) | 테스트가 도는 환경 |

압축을 풀기 전에 `.sha256` 파일로 확인하세요(`sha256sum -c`, Mac은 `shasum -a 256 -c`). 0.1.0 릴리스는 이름을 바꾸기 전에 올린 것이라
`tenrec-desktop-0.1.0-…`입니다. 0.1.3부터 zip은 개인 PC가 아니라 릴리스 태그에서 GitHub Actions가 만듭니다(`.github/workflows/release.yml`,
빌드 전에 리눅스 테스트를 먼저 돌립니다).

**`claude`(Claude Code)가 설치되고 로그인되어 있어야 합니다.** 이 앱은 `claude`를 실행할 뿐 대신하지 않습니다.

**Windows.** 압축을 풀고 `karsenia-desktop.exe`를 실행합니다. `.exe`는 **서명되어 있지 않습니다**. Windows SmartScreen이나 회사 보안 제품이
모르는 프로그램이라고 경고할 수 있습니다. 압축 안의 `sign-windows.ps1`은 본인 PC에서 자체 서명 인증서로 서명합니다. 변조 여부를 알 수 있게 될
뿐, 보안 제품이 신뢰하게 만들지는 못합니다. 회사 보안 제품을 우회하려 하지 말고, 관리자에게 이 파일을 허용해 달라고 요청하세요.

**macOS(실험적).** 압축을 풀고 `Karsenia.app`을 응용 프로그램 폴더로 옮겨 엽니다. Apple 개발자 서명과 공증이 없고(임시 서명만 있음) macOS가
확인할 수 없다고 하므로, 본인 Mac에서는 우클릭 → 열기 → 열기, 또는 시스템 설정 → 개인정보 보호 및 보안 → "그래도 열기"로 허용합니다.
회사에서 관리하는 Mac이면 관리자에게 문의하세요. Finder에서 연 앱은 셸의 `PATH`를 받지 못하므로, 앱은 `claude`가 흔히 있는 곳
(`~/.local/bin`, `~/.claude/local`, `~/.npm-global/bin`, `~/.bun/bin`, `~/.volta/bin`, `/opt/homebrew/bin`, `/usr/local/bin`)을 찾아봅니다. 다른 곳에
있으면 `TENREC_CLAUDE=/전체/경로/claude`를 지정하고 그 터미널에서 앱을 시작하세요. macOS에는 알림과 트레이 아이콘이 없습니다. zip 안의 `READ-ME-FIRST.txt`에도 같은 내용이 있습니다.

**코드 서명.** Windows 프로그램은 **서명되어 있지 않습니다**. SignPath Foundation(오픈소스 무료 코드 서명) 신청은 거절되었고 다시 신청할 계획은 없습니다.
내려받은 zip은 `.sha256` 파일로 확인하세요. 릴리스를 어떻게 빌드하는지는 [CODE_SIGNING.md](CODE_SIGNING.md)를 보세요.

**제거.** 설치되는 것은 없습니다. 압축을 푼 폴더(Windows) 또는 `Karsenia.app`(macOS)을 지우면 됩니다. 채팅과 설정은 데이터 폴더
(`~/.local/share/tenrec`, Windows는 `%USERPROFILE%\.local\share\tenrec`)에 남으므로, 없애려면 그 폴더도 지우세요. 채팅의 worktree는 `~/tenrec-worktrees`(또는
`worktree_root`)에, 브랜치 `tenrec/<id>`는 프로젝트에 있으니 데이터를 지우기 전에 채팅에서 정리하세요.

## 처음 실행

1. Claude Code를 설치하고 터미널에서 한 번 `claude`로 로그인합니다.
2. 앱을 시작합니다. **새 대화**에서 프로젝트 폴더를 고르고, 필요하면 모델, 계정, 권한 모드를 고른 뒤 시작합니다.
3. 메시지를 보냅니다. Claude가 권한이 필요한 도구를 실행하려 하면 카드가 클릭을 기다립니다(스스로 허용하는 것은 없습니다).
4. 데이터 폴더마다 앱은 하나만 실행됩니다. 이전 빌드가 켜져 있으면 트레이 아이콘에서 먼저 종료하세요.

화면은 시스템 테마 또는 설정에서 고른 테마를 따르고, 인터페이스는 한국어와 영어입니다(설정 → 언어).

## 데스크톱 앱 둘러보기

사이드바에 계정 선택, 페이지, 검색창, 채팅 목록이 있습니다. 페이지는 `Alt+1` … `Alt+8`(또는 `Ctrl+1` … `Ctrl+8`), 사이드바, 명령 팔레트(`Ctrl+K`)로
갑니다. `Ctrl+=`, `Ctrl+-`, `Ctrl+0`은 창 전체 확대·축소입니다.

| 페이지 | 키 | 용도 |
|---|---|---|
| 대화 | `1` | 열린 채팅. 헤더에 제목, 상태, 비용, 토큰이 있고, 좁은 창에서 밀려난 것(보관, 이름 변경, 텍스트로 보기, 디버그, 다른 계정으로 이어 가기, 삭제)은 **더 보기**(`⋯`) 메뉴에 있습니다 |
| 메모리 | `2` | 프로젝트와 사용자의 메모. Claude가 제안하고 사용자가 승인합니다 |
| 스킬 | `3` | 위험 보고서와 버전 기록이 있는 스킬 |
| 예약 | `4` | 예약 작업. **설정**(언어, 외관, 글자 크기, 예산, 제공자, 자동 노트 스위치, 정보)은 같은 페이지의 다른 탭이며 사이드바 아래의 버튼으로 엽니다. 계정은 창 위쪽의 **계정 관리** 페이지에서 관리합니다 |
| 파일 | `5` | 프로젝트 파일 트리와 편집기 |
| 팀 | `6` | 채팅의 워크벤치: 목표, 제약, 완료 조건, 가드 단계, 서브 에이전트를 쓰는 팀 모드, 라이브 보기 |
| VHDB | `7` | VHDB 플러그인이 프로젝트에 남긴 것(읽기 전용) |
| **보드** | `8` | **모든 계정의 채팅을 한 줄씩**(아래) |

**보드**는 채팅마다 다음을 보여 줍니다: 상태(질문 대기, 실행 중, 끝남, 종료, 실패), 진행(이번 턴에 가장 많이 쓴 도구와 일한 시간, 또는 멈춘 지 얼마나
됐는지), worktree 채팅의 변경(`+삽입 −삭제 (파일 수)`), 병합 가능 여부(가능, 뒤처짐 n, 충돌 n, 미커밋 n, 막힘, git 설정 변경 …), 비용, 그리고 살펴볼 신호:
같은 호출 반복, 많은 파일 수정, 가드가 막은 호출, 10분 넘는 실행, 직전 턴 실패, 거의 찬 컨텍스트. 질문 대기·실행 중·막힘·신호로 거르고, 필요순·최근
활동·비용·이름으로 정렬합니다. 보드는 보여 주기만 합니다. 줄을 누르면 그 채팅으로 이동하고, 거기서 승인·병합·삭제를 하지 않습니다. worktree는 채팅의
**병합 점검** 버튼과 같은 확인으로, 페이지가 열려 있는 동안만 몇 개씩 봅니다([설계](docs/design/board.md)).

## 기능

### 채팅

채팅마다 `claude` 프로세스 하나가 여러 턴에 걸쳐 대화를 이어 갑니다. 화면에는 글자 스트리밍, 입력과 결과가 보이는 도구 카드, 생각 줄, 표와 코드 블록, 채팅의 비용과 토큰이 나옵니다. 여러 채팅을 나란히 돌릴 수 있고, 사이드바는 채팅을 프로젝트 폴더별로 묶어 보여 줍니다.

![스트리밍 답변과 도구 카드가 있는 채팅 화면(데모 프로젝트, 가상 데이터)](docs/images/chat-ko.webp)

*데모 프로젝트 `demo-shop`의 채팅: 도구 카드, diff로 보이는 파일 수정, 상태·비용·토큰이 있는 헤더. 가상 데이터입니다.*

- **도구 카드.** 한 줄 머리에 도구 이름, 한 줄 요약, 수정 도구의 `+N −M`, 상태(실행 중, 완료, 오류, 가드가 막음)가 나옵니다. 누르면 펼쳐집니다. 파일 수정은 diff(최대 120줄), 그 밖의 도구는 입력과 결과가 나옵니다. 서브 에이전트는 부모 카드 아래에 들여써 붙습니다. 도구·생각 단계가 3개 이상 이어지면 "작업 N단계" 한 줄로 묶입니다.
- **쓰기.** `Enter`로 보내고 `Shift+Enter`로 줄을 바꿉니다. 파일은 첨부 버튼으로 붙이고 이미지는 `Ctrl+V`로 붙여 넣습니다. 한 메시지에 첨부 최대 10개, 파일 하나 25MB까지입니다. 이미지와 PDF는 그대로 모델에 가고, 작은 글자 파일은 메시지에 끼워 넣고, 그 밖의 파일은 앱이 채팅을 위해 만든 폴더에 저장합니다. 드래그 앤 드롭은 지원하지 않습니다. Claude가 일하는 동안 보내기 버튼은 **중단**으로 바뀌며, 중단해도 이미 한 일은 되돌려지지 않습니다.
- **읽기.** 30줄을 넘는 코드 블록은 12줄만 보이고 펼칠 수 있습니다. 링크를 누르면 열리지 않고 주소가 복사됩니다. **텍스트로 보기**는 대화 전체를 선택·복사할 수 있는 한 덩어리 글로 보여 줍니다(그 시점의 스냅샷이며, 20만 자를 넘으면 앞부분이 빠집니다).
- **기다림과 재시작.** 백그라운드 명령이나 백그라운드 서브 에이전트가 도는 동안 채팅은 "대기 · 백그라운드 N"으로 보이고, 끝나면 이어서 진행합니다. 재시작하면 채팅은 기록 파일에서 복원되고, 다음 메시지가 이전 대화를 이어 시작합니다(`--resume`). Claude Code가 그 대화를 더 이상 기억하지 못하면 그렇게 알려 주고 다음 메시지부터 새 대화로 시작합니다.
- **헤더와 더 보기(`⋯`) 메뉴.** 모델 상자(턴 사이에 모델을 바꿉니다. `/model 이름`과 같음), **이름 변경**(최대 60자), **텍스트로 보기**, **디버그**, **전체 복사**, **계정 전환**, **삭제**, 그리고 **보관**(삭제 대신 치워 두기. 보관한 채팅은 **보관함**을 켜거나, 실행 중·질문 대기 중일 때만 목록에 나옵니다). 창이 좁으면 일부가 `⋯` 메뉴로 들어갑니다. 정리하지 않은 작업 트리가 있는 채팅은 삭제할 수 없습니다.

[설명서: 대화 화면](docs/wiki/03-Chat-Screen.md) · [설명서: 새 대화](docs/wiki/02-New-Chat.md)

### 권한은 사용자 몫

`--permission-prompt-tool stdio`로 `claude`를 띄웁니다. Claude Code가 도구를 실행해도 되는지 물으면 창에 카드가 뜨고 사용자를 기다립니다.

![명령, 영향받는 파일, 버튼이 있는 권한 요청 카드(데모 프로젝트, 가상 데이터)](docs/images/permission-ko.webp)

*데모 프로젝트에서 셸 명령에 대해 뜬 권한 요청 카드. 가상 데이터입니다.*

- 카드에는 명령 또는 도구 입력 전체, 도구 종류, 작업 디렉터리, 바꾸거나 읽을 파일, 요청 목적이 나오고, 파일을 바꾸거나 명령을 실행할 수 있는 도구에는 빨간 경고가 붙습니다. 보이지 않는 문자와 방향을 바꾸는 문자는 숨기지 않고 `<U+202E>`처럼 글로 써서 보여 줍니다.
- **거절**(선택 입력인 거절 사유는 Claude에게 전달됨) 또는 **이번만 허용**을 누릅니다. `Esc`는 거절, `Enter`는 이번만 허용입니다(거절 사유를 입력하는 중에는 허용으로 처리되지 않음).
- Claude Code가 허용 규칙을 제안했으면 버튼이 둘 더 나올 수 있습니다. **이번 실행 동안 허용**(그 `claude` 프로세스가 사는 동안)과 **이 프로젝트에서 항상 허용**(Claude Code가 프로젝트의 `.claude/settings.local.json`에 규칙을 씁니다. 데스크톱 앱의 프로젝트 홈 → 설정에서 지울 수 있습니다)입니다. 앱이 규칙을 직접 만들지는 않으며, `*`가 든 규칙은 그렇다고 표시됩니다.
- 시간 제한도 자동 허용도 없습니다. 답은 화면에 보인 그 요청에만 묶이고 첫 답만 인정됩니다. 앱을 닫으면 기다리던 요청은 다시 열 때 `요청이 취소되었습니다`로 정리됩니다.
- 결정 순서: 먼저 Claude Code 자체 설정(허용·거부 규칙, 권한 모드, 훅)이 터미널과 똑같이 결정하므로 `claude`를 실행해도 되는 프로젝트만 여세요. 그다음 앱의 **가드** 훅(데스크톱 앱에 내장된 워크벤치의 일부)이 도구 호출을 실행 직전에 읽고 막거나, 묻거나, 통과시킵니다. 가드는 스스로 허용하지 않습니다. 기본값으로 `git push --force`, `git reset --hard`, `rm -r`, 앱 자신의 데이터 폴더를 건드리는 호출을 막고, 비밀 파일, `curl … | sh`, CI·git 훅 파일에 대해서는 묻습니다. 가드 단계(꺼짐·관대·균형·엄격)는 팀 페이지에서 정합니다. 작업 흐름의 안전장치일 뿐 샌드박스가 아닙니다.
- 권한 모드(기본, 편집 자동 허용, 계획만, 자동 검토, 묻지 않고 거부, 모든 확인 건너뛰기)는 채팅을 만들 때 정하며 이후에는 바꿀 수 없습니다. 모든 확인 건너뛰기는 한 번 더 확인을 받고 기억되지 않습니다.

[설명서: 권한과 프로젝트 확인](docs/wiki/04-Permissions-and-Project-Check.md)

### 프로젝트 확인과 프로젝트 신뢰

일반 채팅이 프로젝트에서 `claude`를 띄우기 전에, 앱은 그 프로젝트의 파일 세 개만 읽습니다. `.claude/settings.json`, `.claude/settings.local.json`, `.mcp.json`입니다(256KiB보다 큰 파일은 읽지 않고, 심볼릭 링크는 따라가지 않습니다). 명령을 실행하거나, 접속을 바꾸거나, 허용 범위를 넓힐 수 있는 항목이 있으면 데스크톱 앱이 메시지를 멈추고 카드를 띄웁니다.

![프로젝트 폴더, 최근 프로젝트, 기억된 설정 줄이 있는 새 대화 폼(데모 프로젝트, 가상 데이터)](docs/images/newchat-ko.webp)

*`~/projects/demo-shop`에 대한 새 대화 폼. 카드 아래 줄은 지난 채팅의 설정으로 채웠다고 알려 줍니다. 가상 데이터입니다.*

- 항목은 **위험**(훅, 접속 주소·인증·실행 환경을 바꾸는 환경변수, 자격 증명 명령, 제한 없는 명령 허용 규칙, 기본 모드 `bypassPermissions`·`dontAsk`, 자동 승인된 MCP 서버, 프로젝트가 켠 플러그인), **주의**(넓은 편집·접속 허용 규칙, 알 수 없는 환경변수, 추가 폴더, 읽을 수 없는 파일), **참고**로 나뉩니다. 위험이나 주의가 있을 때만 카드가 뜹니다. 값은 보여 주지 않고 키 이름, 이벤트 이름, 명령의 첫 단어만 보여 줍니다(`NAME=•••`).
- 선택지는 셋입니다. **이대로 신뢰**(이 채팅에서만, 보여 준 그 설정 그대로), **설정 없이 시작**(채팅이 사용자 설정만 읽습니다. 프로젝트의 `CLAUDE.md`와 `.claude`는 적용되지 않으며, 그 채팅에서 `claude`가 이미 실행 중이면 고를 수 없음), **나중에**(아무것도 기록하지 않고 메시지는 입력창으로 돌아옴). 결정한 뒤에는 메시지를 직접 다시 보내야 합니다. 자동으로 다시 보내지 않습니다.
- **이 프로젝트에서 기억**은 신뢰를 계정별·프로젝트 폴더별로 `project_trust.json`에 저장합니다(해시만). 새 채팅은 위험한 부분이 그대로일 때만 카드를 건너뛰고, 바뀌었으면 다시 묻습니다. 파일이 링크이거나, 너무 크거나, 읽을 수 없으면 이 버튼이 없고, worktree 채팅은 매번 묻습니다. 거절한 질문은 기억하지 않습니다. 새 대화 폼이 신뢰가 기억되어 있음을 알려 주고 **신뢰 잊기** 버튼이 있습니다.
- 확인하지 않는 것: 훅이 부르는 스크립트의 내용, `CLAUDE.md`, 스킬, 상위 폴더. 제공자·컨테이너 채팅은 프로젝트 설정을 아예 읽지 않습니다. 웹 화면에는 카드가 없고 이유를 글로 보여 주므로, 결정은 데스크톱 앱에서 해야 합니다. 이 확인은 위험을 줄일 뿐 샌드박스가 아닙니다.

[설명서: 권한과 프로젝트 확인](docs/wiki/04-Permissions-and-Project-Check.md)

### 기억하는 새 대화 폼

**새 대화**에 꼭 필요한 것은 프로젝트 폴더 하나입니다(직접 입력, **찾아보기…**, 또는 최대 8개의 **최근 프로젝트** 중 하나 클릭). 나머지는 모두 선택입니다. 대화 이름, 모델, 계정, 권한 모드, 별도 작업 트리, 그리고 제공자를 등록해 두었다면 제공자입니다.

- 폴더를 고르면 폼이 그 프로젝트에서 지난번에 쓴 모델, 권한 모드, 계정, 작업 트리 선택을 채웁니다. 이미 직접 손댄 칸은 덮어쓰지 않습니다. 채웠다면 "이 프로젝트의 마지막 대화 설정을 채웠습니다." 줄이 나오고 **기본값으로** 버튼으로 되돌릴 수 있습니다.
- **모든 확인 건너뛰기** 모드는 기억하지 않으며, 제공자·컨테이너 채팅에는 아무것도 기억하지 않습니다. 프로젝트는 최대 200개까지 `project_defaults.json`에 보관합니다(권한 `0600`, 비밀 없음).
- 폼이 스스로 채운 지 0.7초 안에 **대화 시작**을 누르면 첫 클릭은 안내만 띄웁니다. 채워진 값을 눈으로 확인하라는 뜻입니다.
- **대화 시작**을 누르면 폴더가 실제로 있는 절대 경로여야 하고, 파일 시스템 루트나 홈 폴더 자체이면 안 됩니다. 보통 첫 메시지를 보낼 때 `claude`가 시작됩니다.
- **기존 Claude Code 세션 불러오기…**는 터미널에서 만든 세션을 가져오는 화면을 엽니다("메모리·스킬·검색" 참고).
- 앞 절의 신뢰 기억 줄과 **신뢰 잊기** 버튼도 이 폼에 있습니다.

[설명서: 새 대화](docs/wiki/02-New-Chat.md)

### 보드(병렬 에이전트를 한눈에)

**보드** 페이지(`Alt+8`)는 사이드바가 어느 계정을 보여 주든 상관없이 모든 계정의 채팅을 한 줄씩 보여 줍니다. 다른 계정에서 기다리는 질문을 놓치지 않게 하려는 것입니다. 읽기 전용이라서, 줄을 누르거나 `Enter`를 치면 그 채팅으로 이동할 뿐이고 거기서 승인·병합·삭제를 하지 않습니다.

![채팅마다 한 줄씩, 상태·진행·변경·병합·비용이 보이는 보드(데모 프로젝트, 가상 데이터)](docs/images/board-ko.webp)

*데모 프로젝트의 채팅 여러 개가 있는 보드. 질문을 기다리는 것과 worktree에 있는 것이 섞여 있습니다. 가상 데이터입니다.*

- 열은 **상태**(종료, 질문 n, 실행, 실패, 끝남), **대화**, **진행**(이번 턴에 가장 많이 쓴 도구와 일한 시간, 또는 멈춘 지 얼마나 됐는지), **변경**(`+삽입 −삭제 (파일 수)`, worktree 채팅만), **병합**(가능, 가능 · 뒤처짐 n, 충돌 n, 미커밋 n, 막힘, 변경 없음, 정리됨, git 설정 변경, 확인 필요, 확인 실패), **비용**입니다. 요약 줄에는 실행·질문 대기·병합 가능 채팅 수와 비용 합계(추정)가 나옵니다.
- 대화 제목 아래에 살펴볼 신호가 나옵니다. 같은 호출 반복(연속 5번), 수정한 파일 n개(20개 단위), 가드 차단, 오래 걸림(10분 이상), 직전 턴 실패, 컨텍스트 85% 이상입니다.
- 필터는 전체, 질문 대기, 실행 중, 충돌·막힘, 이상 신호. 정렬은 주의순(기본), 최근 활동, 비용 높은 순, 이름순입니다. `↑` `↓`로 줄을 고르고 `Enter`로 엽니다.
- worktree 줄은 채팅의 **병합 점검**과 같은 확인으로, 한 번에 최대 3개씩, 보드 페이지가 열려 있고 새 대화 폼이 가리지 않을 때만 확인합니다. 보드는 약 1.5초마다 갱신되며 프롬프트나 도구 입력은 보여 주지 않습니다.
- 아직 없는 것: 웹 보드, 계정별 한도 막대, 채팅 둘의 비교, 같은 작업을 여러 worktree에 나눠 주기. 비용은 추정치입니다. Windows와 macOS에서는 확인하지 못했습니다.

[설명서: 보드](docs/wiki/17-Board.md) · [설계](docs/design/board.md)

### 채팅별 git worktree

새 대화 폼에서 **별도 작업 트리에서 시작 (새 git 브랜치)**를 켜면, 채팅은 프로젝트의 복사본인 git worktree에서 일합니다. 프로젝트의 현재 커밋에서 새 브랜치 `tenrec/<id>`를 만듭니다. 그러면 여러 채팅이 서로의 수정을 덮어쓰지 않고 병렬로 편집할 수 있습니다.

- 커밋이 하나 이상 있는 브랜치 위의 git 프로젝트여야 합니다. 폴더는 `<worktree 루트>/<프로젝트>-<해시>/<id>`이고, 루트는 `<데이터>/settings.json`의 `worktree_root`, 없으면 `~/tenrec-worktrees`입니다. 커밋 안 된 변경과 `.env` 같은 무시된 파일은 따라오지 않습니다. 컨테이너와는 함께 쓸 수 없습니다.
- 채팅 헤더의 **작업 트리** 칩이 버튼 세 개가 있는 카드를 엽니다. **병합 점검**은 읽기만 합니다. 앞선 커밋 수, 바뀐 파일과 줄 수, 원본 브랜치가 얼마나 움직였는지, 커밋 안 된 파일, 원본 폴더가 맞는 브랜치에 있는지, 충돌할 파일을 알려 줍니다. **병합**은 점검에서 본 바로 그 커밋만 원본 브랜치에 병합 커밋으로 합칩니다(push·fetch 없음). 점검 뒤 어느 한쪽 브랜치가 움직였으면 거절하고 다시 점검하며, 충돌하면 중단하고 원본을 원래대로 둡니다. 이 커밋에는 사용자의 git 훅이 실행되지 않습니다. **정리**는 `git worktree remove`로 worktree를 지우며 채팅은 읽기만 가능하게 남습니다. 브랜치는 모든 커밋이 이미 기준 브랜치에 있을 때만 자동으로 지우고, 아니면 묻습니다.
- 프로그램을 실행할 수 있는 프로젝트의 git 설정은 지문으로 감시합니다. 채팅을 만든 뒤 바뀌었으면 앱은 아무것도 실행하지 않고, **이 설정을 받아들임**을 누를 때까지 바뀐 내용을 보여 줍니다.
- 하지 않는 것: push, pull request, 여러 채팅의 한꺼번에 병합. 정리하기 전까지 worktree는 원본 저장소에 계속 쌓이므로, 데이터 폴더를 지우기 전에 채팅에서 정리하세요. macOS에서는 확인하지 못했고, Windows에서는 손으로만 써 봤습니다.

[설명서: 작업 트리](docs/wiki/18-Worktrees.md)

### 계정

계정은 Claude Code 로그인 하나와 그 로그인 전용 설정 폴더, 메모, 스킬, 기록 색인, 사용 한도를 묶은 단위입니다. 예를 들어 **Personal**과 **Work**를 서로 섞이지 않게 둘 때 씁니다. 기본 계정은 `claude`가 이미 쓰는 로그인(`~/.claude`)이고, 추가 계정은 Claude와 Codex를 합쳐 8개까지 만들 수 있습니다.

![기본 계정과 사용 한도가 있는 두 번째 계정이 보이는 계정 화면(데모 프로젝트, 가상 데이터)](docs/images/accounts-ko.webp)

*Personal과 Work 두 계정과 각 사용 한도 줄이 있는 계정 화면. 가상 데이터입니다.*

1. 창 위쪽의 **계정 관리**를 열고 Claude 또는 Codex를 고른 뒤 이름(1~40자)을 쓰고 **추가**를 누릅니다.
2. 로그인은 직접 합니다. 계정 카드가 본인 터미널에서 실행할 명령을 보여 줍니다(Claude는 `CLAUDE_CONFIG_DIR=<폴더> claude auth login`). Windows에서는 **로그인 창 열기**가 대신 띄워 줍니다. 앱은 토큰을 읽지도 저장하지도 않습니다.
3. 사이드바 위쪽의 선택 상자 하나로 계정을 고릅니다. 이 선택이 보이는 채팅, 메모, 스킬, 검색 결과, 사용량 숫자와 새 대화의 계정을 정합니다. 다른 계정의 채팅이 답을 기다리면 `⚠`, 일하는 중이면 `●` 배지가 개수와 함께 보입니다.

- 채팅은 만들어진 계정에 묶입니다. **계정 전환**(더 보기 메뉴)은 Claude 세션 파일을 다른 계정의 폴더로 복사해 그 계정에서 이어 가는 새 채팅을 엽니다. 턴이 진행 중이거나 제공자·컨테이너·worktree 채팅이면 거절됩니다.
- Codex 계정: 로그인 상태 확인, 로그아웃, 삭제와, 데스크톱 창에서 이 계정으로 `codex`로만 도는 대화 만들기(샌드박스는 읽기 전용이나 작업 폴더 쓰기, Claude는 실행되지 않음). 모델은 `codex`가 계정에 주는 목록에서 고릅니다(만들 때, 그리고 대화 머리글에서 턴 사이에). 메모, 스킬, 한도, 첨부, 웹 화면에서 만들기는 없습니다.
- 예약 작업은 항상 기본 계정으로 실행됩니다. 자동 저장과 스킬 자동 제안 스위치는 모든 계정에 공통입니다.
- 사용을 구분해 줄 뿐 격리는 아닙니다. 사용자 권한으로 실행되는 것은 모든 계정 폴더를 읽을 수 있고, 모든 계정이 `CLAUDE.md`와 설정이 있는 프로젝트 폴더를 공유합니다.

[설명서: 계정](docs/wiki/05-Accounts.md)

### 사용량, 비용, 예산

위쪽 막대의 사용량 칩(예: `5시간 85%`)을 누르면 지금 보는 계정의 사용 한도 카드가 열립니다.

![5시간·주간 한도, 비용, 예산이 보이는 사용 한도 카드(데모 프로젝트, 가상 데이터)](docs/images/usage-ko.webp)

*사용 한도 카드: 한도 창, 오늘·7일·이번 달 비용, 예산 줄. 가상 데이터입니다.*

- **한도.** 5시간 창, 주간 창, 모델별 주간 창이 막대와 초기화까지 남은 시간으로 나옵니다. 값은 실행 중인 `claude`가 턴이 끝날 때마다 알려 주는 것이라서, 이 앱에서 마지막으로 돌린 턴만큼만 최신입니다. **새로 고침**은 계정마다 `claude -p /usage`를 한 번 실행합니다(같은 계정은 1분에 한 번까지). 이 명령은 모델을 호출하지 않아 토큰이 들지 않습니다. 초기화 시각이 지난 창은 옛 퍼센트 대신 "현재 사용량 모름"으로 보입니다. 채팅 헤더의 토큰·컨텍스트 칸은 70%, 80%, 90%에서 색이 바뀝니다.
- **비용.** 오늘, 최근 7일, 이번 달은 Claude Code의 가격표로 계산한 추정치입니다. 구독 요금제에서는 같은 사용량을 API 가격으로 환산한 값이며 청구액이 아닙니다. 합계는 날짜와 키별 숫자로만 `costs.json`에 저장되며(100일), 대화 내용은 들어 있지 않습니다. 제공자 채팅의 비용은 따로 기록되어 예산에만 합산됩니다.
- **예산.** **설정 → 비용 예산 (추정, USD)**에 하루와 한 달 금액을 달러로 씁니다(0보다 크고 100000 이하, 비우면 예산 없음). 모든 계정과 제공자를 합쳐 셉니다. 카드의 줄은 80%에서 주황, 100%에서 빨강이 되고, 예산에 닿으면 하루 또는 한 달에 한 번 알림이 갑니다. 예산은 알리기만 하며 채팅을 멈추거나 막지 않습니다.

[설명서: 사용량·비용·예산](docs/wiki/07-Usage-Cost-Budgets.md)

### 모델 제공자와 게이트웨이

**모델 제공자**는 Anthropic 호환 주소와 거기에 보낼 키를 적어 둔 항목입니다(최대 20개). 새 대화 폼의 **프로바이더**에서 고르면 그 채팅을 회사 프록시, 게이트웨이, 내 컴퓨터의 호환 서버로 보냅니다. 앱이 API를 직접 부르는 것은 아니며, 그 채팅의 `claude`를 주소와 키가 든 환경으로 띄울 뿐입니다.

- **설정 → 모델 제공자**에서 추가합니다. 이름, 주소(`https://`. 일반 `http://`는 `localhost`, `127.0.0.1`, `[::1]`만), 키를 보내는 방식(**Bearer**, **x-api-key**, **헤더만**, **계정 로그인**), 키, 선택적인 기본 모델, opus·sonnet·haiku 대신 쓸 이름, 키가 들어갈 자리를 `{key}`로 적는 요청 헤더 줄(최대 8줄)을 씁니다. 키는 `providers.json`(권한 `0600`)에 저장되고 다시 보여 주지 않으며, 대화에서 키 전체가 한 덩어리로 나타나면 가려집니다.
- 제공자 채팅은 그 제공자에 평생 묶입니다. 프로젝트의 Claude Code 설정을 읽지 않고, 메모·스킬·기록 검색이 없으며, 기록 색인에 들어가지 않고, Anthropic 한도로 세지 않습니다. 제공자는 제3자라서 Claude가 읽은 파일과 명령 출력을 포함한 대화 전체를 봅니다. 거기서는 권한 카드가 유일한 방어선이니 읽고 승인하세요.
- **게이트웨이**는 키를 보내는 방식이 **계정 로그인**인 제공자입니다. 한 계정에 묶이고 채팅 헤더에서 켜고 끌 수 있습니다. 그 계정의 로그인 토큰이 입력한 주소로 전송되므로 믿을 수 있는 주소에만 쓰세요. 켤 때는 확인을 받습니다.
- 선택 사항이며 실험적입니다. 제공자 채팅을 `docker`나 `podman` 컨테이너에서 실행할 수 있습니다(제공자 카드 맨 아래에서 런타임의 절대 경로와 직접 받아 둔 이미지를 지정). 실행기를 흉내 내는 시험용 프로그램으로만 검증했고 실제 docker·podman으로 돌려 본 적은 없습니다. Windows에서는 쓸 수 없고, `localhost` 제공자와 계정 로그인 게이트웨이에는 거절됩니다.

[설명서: 제공자와 게이트웨이](docs/wiki/06-Providers-and-Gateways.md)

### 메모리, 스킬, 검색

세 가지 모두 계정별로 따로 저장되며, 제공자·게이트웨이 채팅에는 전달되지 않습니다.

- **메모리.** 프로젝트나 사용자에 대한 300자 이내의 메모입니다. 채팅의 `claude` 프로세스가 시작될 때 승인된 메모 최대 20개(2KB)가 지시가 아닌 배경 사실로 전달됩니다. 메모는 직접 쓰거나(메모리 페이지의 **추가**), Claude가 `memory_save`로 저장하거나(매번 권한 카드를 거침), 자동 저장으로 생깁니다(기본값 꺼짐. 작은 `haiku` 실행이 자동 저장을 켠 뒤에 쓴 사용자 메시지만 읽으며 하루 최대 40회). 사용자에 대한 메모와 명령처럼 보이는 메모는 승인을 기다립니다. 키나 토큰처럼 보이는 글은 거부됩니다. 삭제한 메모는 7일 동안 되돌릴 수 있습니다. 실행 중인 채팅은 프로세스가 다시 시작될 때까지 새 메모를 받지 못합니다.
- **스킬.** 스킬은 Claude에게 주는 `SKILL.md` 절차서입니다. 앱은 스킬을 스스로 켜지 않습니다. 스킬은 제안으로 시작합니다(채팅의 **이 대화로 스킬 제안** 버튼, 또는 도구를 많이 쓴 긴 작업 뒤의 자동 제안이며 기본값 꺼짐). 앱이 만든 위험 보고서를 읽고 사용자가 승인해야 비로소 쓰입니다. **고쳐야 할 문제**가 있으면 승인할 수 없고 **읽어야 할 경고**는 확인 체크가 필요합니다. 버전은 최근 5개를 보관하고 이전 버전으로 되돌릴 수 있으며, 삭제한 스킬은 7일 동안 되돌릴 수 있습니다. 스킬은 `tenrec`이라는 일회용 플러그인 폴더로 채팅에 전달됩니다.
- **검색.** 사이드바의 검색창 **모든 대화에서 검색**은 지금 보는 계정의 모든 채팅에서 내가 쓴 글, Claude의 답, 도구 이름과 짧은 요약, 도구 결과의 앞 2KB를 찾습니다. 의미가 아니라 글자 포함 검색이며, 공백으로 나눈 최대 8개 단어가 모두 들어 있어야 합니다. 색인(`index.sqlite`)은 캐시라서 없어져도 채팅 기록에서 다시 만들어집니다. 채팅 글이 평문으로 들어 있으므로 데이터 폴더를 백업할 때 주의하세요. 생각 줄, 이미지, 서브 에이전트 메시지는 색인되지 않습니다.
- **불러오기.** **CLI 세션**(또는 새 대화 폼의 **기존 Claude Code 세션 불러오기…**)은 터미널에서 만든 세션 목록을 보여 주고, 불러오면 `--resume`으로 그 세션을 이어 가는 새 채팅을 엽니다. 마지막 최대 400개 이벤트(4MB 이내)는 화면에 보여 주기 위해서만 복사하며 원본 파일은 건드리지 않습니다. 불러온 메시지는 자동 메모와 스킬 제안의 재료가 되지 않고, 보드 집계에 들어가지 않으며, 그 세션의 이전 비용은 합계에 더해지지 않습니다.

[설명서: 메모리](docs/wiki/09-Memory.md) · [스킬](docs/wiki/10-Skills.md) · [검색과 가져오기](docs/wiki/11-Search-and-Import.md)

### 예약 작업

예약 작업은 정해진 시각에 사용자가 지켜보지 않아도 `claude -p`로 프롬프트를 실행합니다. 읽기 전용이고, 서로 섞을 수 없는 두 종류가 있습니다. **파일 읽기**(프로젝트 폴더 하나 안에서 `Read`, `Grep`, `Glob`)와 **웹**(적어 둔 사이트 1~20개에 대해서만 `WebFetch`, 그리고 `WebSearch`)입니다. 파일 수정, `Bash`, 서브 에이전트는 없습니다.

1. **예약** 페이지(`Alt+4`)에서 **예약 실행 켜기 (앱이 켜져 있는 동안만 실행됩니다)** 스위치를 켭니다. 기본값은 꺼짐입니다.
2. 양식을 채웁니다. 이름, 지시(4000자까지, 매 실행은 이전 맥락 없이 시작), 종류, 폴더 또는 사이트, 시각(선택한 요일의 매일 정해진 시각, 또는 15분~31일 간격), 모델(`sonnet`, `haiku`, `opus`), 최대 턴(1~50, 기본 20), 실행당 최대 비용(0.01~5달러, 기본 0.5달러), 시간 제한(30초~30분, 기본 10분)입니다. **지금 실행**은 스위치가 꺼져 있어도 됩니다.
3. 최근 실행 목록에서 결과를 봅니다. 결과는 보여 주기만 하고 메모, 스킬, 검색에 들어가지 않으며, 웹 결과에는 바깥 글이 섞였을 수 있다는 표시가 붙습니다.

- 앱이 켜져 있는 동안만 실행됩니다. 앱이 꺼져 있거나 컴퓨터가 잠자는 사이에 지나간 시각은 따라잡지 않고 "놓침"으로 기록합니다. 실행은 한 번에 하나, 하루 최대 20번이고 작업은 30개까지입니다. 사용자·프로젝트의 Claude Code 설정, 훅, `CLAUDE.md`는 적용되지 않고 플러그인, MCP 서버, 스킬도 불러오지 않습니다.
- 양식에 계정을 고르는 칸이 없으며 예약 실행은 기본 로그인을 씁니다. "한 번만 실행"하는 종류는 없습니다. 시계를 30초마다 확인하므로 실행이 최대 약 30초 늦게 시작될 수 있습니다.

[설명서: 예약](docs/wiki/12-Schedule.md)

### 파일과 편집기

**파일** 페이지(`Alt+5`)는 열려 있는 채팅의 프로젝트 폴더를 한 번에 한 폴더씩 보여 주고, 텍스트 파일을 열어 고치는 편집기를 제공합니다.

![프로젝트 트리와 열린 Markdown 파일이 있는 파일 화면(데모 프로젝트, 가상 데이터)](docs/images/files-ko.webp)

*데모 프로젝트의 파일 화면: 왼쪽에 트리, 가운데 편집기에 열린 파일. 가상 데이터입니다.*

- 트리에서 파일을 엽니다. 보기 화면에서는 Markdown을 렌더링하고 흔한 소스 파일에 구문 색을 입히며, **편집**으로 바꿔 글을 고칩니다. `Ctrl+S`로 저장합니다(임시 파일에 쓴 뒤 이름을 바꿔 교체). 데스크톱 창은 UTF-8 텍스트 256KB까지 열며, 줄바꿈이 섞인 파일은 읽기 전용으로 열립니다.
- 열어 둔 파일이 디스크에서 바뀌면(Claude의 턴이 끝났을 때나 다른 프로그램), 내가 고치지 않았을 때는 다시 읽어 오고, 고치는 중이면 저장할 때 덮어쓸지 물어서 수정이 조용히 사라지지 않게 합니다.
- 새 파일, 새 폴더, 이름 변경, 삭제는 항목마다 있는 메뉴에서 합니다. 삭제는 항목을 프로젝트 안의 `.tenrec-trash`로 옮기며(10초 동안 되돌리기, 이후 **복원**), 디스크에 남아 있고 그 프로젝트의 채팅이 읽을 수 있으니 민감한 파일은 영구 삭제하세요. 나중 채팅이 읽거나 실행하는 곳(`.claude/`, `.mcp.json`, `CLAUDE.md`, `.env`, git 훅 등)에 저장하거나 삭제할 때는 먼저 묻고, `.git`은 거절합니다.
- 프로젝트 밖의 경로, 앱의 데이터 폴더, 홈 폴더 자체, `~/.ssh` 같은 자격 증명 폴더는 거부합니다. 복사와 드래그 앤 드롭은 없습니다.
- 터미널 서랍은 기본으로 꺼져 있습니다. 시작할 때 환경 변수 `TENREC_TERMINAL=1`이 필요하고 Linux·macOS 코드 경로에서만 동작하며(Windows에서는 쓸 수 없음), 컨테이너 채팅에서는 쓸 수 없고 샌드박스도 아닙니다.
- 창 너비가 900px 이상이면 오른쪽 패널에 채팅의 작업 트리 카드와 프로젝트의 작업 폴더 목록이 나옵니다.

[설명서: 파일](docs/wiki/13-Files.md)

### 팀 페이지와 워크벤치

**팀** 페이지(사이드바의 **스마트워크벤치** 항목, `Alt+6`)에는 열려 있는 채팅의 설정이 있습니다. 데스크톱 앱에 내장되어 있습니다(그 채팅에서는 SmartWorkbench 플러그인을 끕니다).

![팀 모드, 계약, 핀, 가드 설정이 있는 팀 화면(데모 프로젝트, 가상 데이터)](docs/images/team-ko.webp)

*데모 프로젝트 채팅의 팀 화면: 팀 모드, 라이브 보기 카드, 계약, 가드. 가상 데이터입니다.*

- **팀 모드**는 채팅의 주 모델이 읽기 전용 보조 둘을 쓰게 합니다. *탐색 담당*(explorer, 검색과 읽기, 기본 모델 `haiku`)과 *설계·검토 담당*(advisor, 큰 수정 전의 설계와 끝났다고 말하기 전의 최종 점검, 기본 `opus`)입니다. 담당별 모델과 노력 수준을 정하고 **적용**을 누릅니다. 보조는 자기 모델로 따로 호출하므로 비싼 모델을 두면 호출마다 비용이 듭니다.
- **작업 계약**은 목표(필수), 제약, 하지 않을 것, 완료 조건과 **핀**(메모나 파일 일부)으로 이루어집니다. **잠금**을 누르면 계약이 모든 메시지에 모델만 보이는 블록으로 붙고, 채팅 기록에는 사용자가 쓴 글만 보입니다. 완료 조건에는 종류 표식(수동, test, build, typecheck, lint, ci)이 있지만, 앱이 테스트나 빌드를 실행하지도 조건을 충족으로 표시하지도 않으며 표시는 사용자만 바꿉니다. 잠긴 계약에 미충족 조건이 있으면 한 턴의 첫 멈춤을 한 번 막는 옵션이 있고, 막을 때마다 모델이 한 턴을 더 씁니다.
- **가드 단계**(off, low, medium, high)와 **일시정지**는 위에서 설명한 권한 가드를 조절합니다. 프로젝트의 `.claude/smartworkbench.json`이 규칙을 더할 수 있지만 가드를 더 엄격하게만 만들 수 있습니다.
- 계약과 핀은 모델에게 하는 부탁이라 모델이 어길 수 있고, 실제로 호출을 막는 것은 가드입니다.

[설명서: 팀과 워크벤치](docs/wiki/14-Team-Workbench.md)

### 라이브 보기

라이브 보기는 채팅이 하는 일을 보여 주는 이 컴퓨터의 읽기 전용 웹 화면입니다. 채팅마다 탭 하나, 지표 타일 8개(분당 호출, 지연, 차단·오류, 대기 중인 질문, 컨텍스트, 토큰, 비용), 위험·가드 표시가 붙은 턴과 도구 호출의 타임라인이 있습니다.

![지표 타일과 도구 호출 타임라인이 있는 라이브 보기(데모 프로젝트, 가상 데이터)](docs/images/live-ko.webp)

*브라우저에서 연 데모 프로젝트 채팅의 라이브 보기. 가상 데이터입니다.*

1. 팀 페이지의 **라이브 보기** 카드에서 **시작**을 누릅니다(웹 서버판에서는 `tenrec --live`).
2. **브라우저로 열기** 또는 **주소 복사**를 누릅니다. 공용 컴퓨터에서는 복사를 쓰세요. 열기는 토큰이 든 주소를 시스템의 열기 프로그램에 명령줄 인자로 넘기기 때문입니다.
3. **중지**를 누르거나 앱을 끝내면 닫힙니다.

- `127.0.0.1`에만 열리고 4317번 포트부터 비어 있는 포트를 쓰며, 토큰은 주소의 `#` 뒤에 있습니다. 같은 컴퓨터의 다른 사용자는 포트에 접속할 수 있으므로 주소를 남에게 주지 마세요. 디스크에는 아무것도 쓰지 않습니다.
- 글은 가린 뒤(키, 토큰, `Authorization` 헤더) 2000자까지만 보내지만 프롬프트와 명령은 그대로 보입니다. 비밀 파일 호출은 입력과 출력을 보내지 않습니다. 스위치를 켜면 프롬프트를 120자로 줄이며 화면 공유에 쓸 수 있습니다.
- 읽기 전용이라 메시지를 보내거나, 권한에 답하거나, 파일을 읽을 방법이 없습니다. 접속하면 채팅의 가장 최근 2000개 항목을 보냅니다.
- 데스크톱 앱은 이것을 시작하지 않으면 네트워크 포트를 열지 않습니다.

[설명서: 라이브 보기](docs/wiki/15-Live-View.md)

### 명령과 "/" 메뉴

입력창에 `/`를 치거나(데스크톱 앱) **명령** 버튼을 누르면 메뉴가 열립니다. 내장 명령 6개가 먼저 나오고, 그 채팅의 스킬과 플러그인 명령이 이어집니다.

- `/compact`(대화를 요약해 줄임. `/compact `를 채워 주므로 지시를 덧붙일 수 있음), `/context`, `/cost`, `/usage`, `/model`(`/model `을 채움. `/model haiku`는 앱이 직접 처리해 모델을 바꿈), `/clear`(먼저 확인을 받음).
- `↑` `↓`, `Tab`, `Enter`로 고르고 `Esc`로 닫습니다. 한 번에 최대 7줄이 보입니다.
- 명령은 단독으로 보내져 Claude Code가 직접 실행하며, 워크벤치 계약 블록은 붙지 않습니다. 스킬과 플러그인 명령은 Claude Code가 첫 메시지 뒤에 알려 주므로 그때부터 나타납니다. `config`, `doctor`, `login` 같은 터미널 화면 전용 명령은 빠집니다.
- Claude가 일하는 동안에는 메뉴가 열리지 않습니다. 웹 화면에는 메뉴가 없지만 명령을 직접 쳐서 보낼 수 있습니다.
- 명령 팔레트(`Ctrl+K`)는 다른 것입니다. 페이지 이동, 새 대화 시작, 설정 열기, 테마 변경, 알림 켜기·끄기를 합니다.

[설명서: 단축키와 명령](docs/wiki/20-Shortcuts-and-Commands.md)

### 알림과 트레이

창을 보고 있지 않을 때 채팅이 사용자를 필요로 하는 순간을 알립니다. 권한이 기다릴 때, 15초 이상 걸린 턴이 끝났을 때, `claude`가 오류로 멈췄을 때, 비용 예산에 도달했을 때입니다. 모든 계정이 대상입니다. 문구는 고정되어 있어서 채팅 제목, 명령, 파일, 답변 내용은 담기지 않습니다.

- **Windows:** 트레이 아이콘의 풍선으로 알립니다. 창을 닫으면 트레이로 숨고 앱은 계속 실행됩니다. 아이콘이나 풍선을 누르면 창이 돌아옵니다. 트레이 메뉴의 **종료**는 앱을 끝내며, 저장하지 않은 파일 수정이 있으면 먼저 묻습니다.
- **Linux:** `notify-send`를 씁니다(8초 표시, 설치되어 있지 않으면 아무 일도 없음). 트레이 아이콘이 없고 창을 닫으면 앱이 끝납니다. 앱이 자기 창이 앞에 있는지 알 수 없어 항상 앞에 있다고 보므로, 열려 있는 채팅에 대한 알림은 오지 않습니다.
- **macOS:** 알림도 트레이 아이콘도 없습니다.
- 알림은 명령 팔레트(`Ctrl+K`)의 **알림 켜기** / **알림 끄기**로 켜고 끕니다. 기본값은 켜짐입니다. 알림은 한 번에 하나, 5초 이상 간격으로, 급한 것부터 나갑니다. 창이 앞에 있고 지금 보고 있는 채팅의 일은 알리지 않습니다.
- 데이터 폴더마다 앱은 하나만 실행됩니다. 두 번째 실행은 거절됩니다(Windows에서는 첫 번째 창을 앞으로 불러냅니다).

[설명서: 알림과 트레이](docs/wiki/08-Notifications-and-Tray.md)

### 인터페이스(언어, 테마, 확대, 팔레트, 단축키)

- **언어:** 한국어 또는 English를 **설정**에서 고릅니다(다시 시작하면 적용). 고르지 않으면 시스템 언어를 따릅니다. `ko`로 시작하면 한국어, 그 밖에는 영어입니다.
- **테마:** 다크(기본), 라이트, 시스템. 시스템은 앱을 시작할 때의 운영체제 설정을 따릅니다. 고르는 즉시 적용됩니다.
- **확대:** 창 전체를 80%~160%에서 10% 단위로 확대·축소합니다. `Ctrl+=`(또는 `Ctrl++`), `Ctrl+-`, `Ctrl+0`, 또는 설정의 **−**, **+** 버튼을 쓰며 값은 기억됩니다. 창의 최소 너비는 760px입니다.
- **페이지:** `Alt+1`~`Alt+8`(또는 `Ctrl+1`~`Ctrl+8`)은 대화, 메모리, 스킬, 예약, 파일, 팀, VHDB, 보드입니다. 설정과 새 대화 폼에는 번호가 없습니다.
- **명령 팔레트:** `Ctrl+K`를 누르고 이름의 일부를 입력합니다. 페이지 이동, **새 대화 시작**, **설정 열기**, **테마: 다크/라이트/시스템**, **알림 켜기/끄기**(터미널을 켰다면 터미널 열기)가 있습니다. 채팅으로 아무것도 보내지 않습니다.
- **그 밖의 키:** `Enter` 보내기, `Shift+Enter` 줄바꿈, 권한 카드의 `Esc` 거절, `Ctrl+S` 파일 저장, 보드의 `↑` `↓` `Enter`. 설정은 데이터 폴더의 `desktop.json`과 `settings.json`에 저장됩니다.

[설명서: 설정](docs/wiki/19-Settings.md) · [단축키와 명령](docs/wiki/20-Shortcuts-and-Commands.md)

### 데스크톱, 웹 화면, 플랫폼

주 프로그램은 네이티브 데스크톱 앱(Slint)입니다. 브라우저가 없고, 라이브 보기를 시작하지 않으면 네트워크 수신 포트도 없습니다. 둘째 형태는 `tenrec` 프로그램이 `127.0.0.1`에서 토큰과 함께 여는 로컬 웹 화면입니다. `cargo run`으로 소스에서 빌드해 쓰며 릴리스 zip에는 들어 있지 않습니다.

- **웹 화면.** 스트리밍, 도구 카드, 서브 에이전트, 이미지, 중단이 있는 채팅과 다섯 페이지(대화, 메모리, 스킬, 예약, 파일), 계정, 제공자가 있습니다. 보드, 팀, VHDB, 사용량 화면, 명령 팔레트와 "/" 메뉴, 알림과 트레이, 프로젝트 확인 카드(이유를 글로 보여 주며 결정은 데스크톱 앱에서 함), CLI 세션 불러오기는 없습니다. `Host`와 `Origin`을 검사하고 토큰이 필요합니다.
- **Windows 10/11(x86-64).** Releases의 zip이며 손으로 확인했고 자동 테스트는 없으며 서명되지 않았습니다. 트레이 아이콘과 풍선 알림이 있습니다. 터미널과 컨테이너는 쓸 수 없습니다. 데이터 폴더는 사용자 프로필 안이어야 합니다.
- **macOS 11 이상(유니버설).** 실험적입니다. CI가 빌드·패키징합니다. 알림과 트레이 아이콘이 없고, Finder에서 연 앱은 셸의 `PATH`를 받지 못하므로 `claude`가 흔히 있는 위치를 찾아봅니다.
- **Linux.** 소스에서 빌드하며 테스트가 도는 환경입니다. 알림은 `notify-send`이고, 컨테이너(실험적)와 터미널을 쓸 수 있습니다.
- `claude`(Claude Code)가 설치되고 로그인되어 있어야 하며 이 앱은 그것을 대신하지 않습니다. 샌드박스가 아니니 터미널처럼 다루세요.

[설명서: 설치와 처음 실행](docs/wiki/01-Install-and-First-Run.md) · [웹 화면](docs/wiki/21-Web-UI.md) · [보안](docs/wiki/23-Security.md)

자세한 설계 메모, 동작 세부, 알려진 한계는 [docs/NOTES.md](docs/NOTES.md)(영어)에, 전체 사용 설명서는 [docs/wiki/Home.md](docs/wiki/Home.md)에 있습니다.

자세한 설계 메모, 동작 세부, 알려진 한계는 [docs/NOTES.md](docs/NOTES.md)(영어)에, 단계별 사용 설명서는 [docs/wiki/](docs/wiki/Home.md)에 있습니다.

## 설정과 데이터

| 무엇 | 어디에 / 어떻게 |
|---|---|
| 세션, 메모, 설정, 로그 | `~/.local/share/tenrec`(Windows는 `%USERPROFILE%\.local\share\tenrec`). `--data <폴더>` 또는 `TENREC_DATA`로 바꿉니다 |
| `claude` 프로그램 | `PATH`에서 찾음(macOS는 흔한 위치도). `--claude <경로>` 또는 `TENREC_CLAUDE`로 지정 |
| 데스크톱 앱의 오류·충돌 로그 | `<데이터>/logs/desktop.log` — 문제가 생기면 이 파일을 보내 주세요 |
| 채팅의 worktree | `<데이터>/settings.json`의 `worktree_root`, 없으면 `~/tenrec-worktrees` |
| 프로젝트별 폼 기본값과 기억된 신뢰 | `<데이터>/project_defaults.json`, `<데이터>/project_trust.json`(권한 `0600`) |

예전 이름이 Tenrec이었습니다. 이미 저장된 것이 사라지지 않도록 데이터 폴더, `TENREC_*` 변수, 웹 서버 프로그램 `tenrec`, MCP 이름 `tenrec`,
`tenrec/<id>` 작업 트리 브랜치는 그 이름을 그대로 씁니다.

## 빌드와 실행

Rust(stable, 릴리스는 1.98.1로 빌드)가 필요하고, 내장 SQLite가 C라서 C 컴파일러도 필요합니다. Linux에서 데스크톱 앱은 fontconfig와 freetype을 링크합니다
(Debian·Ubuntu는 `libfontconfig1-dev libfreetype-dev`).

```sh
cargo run                                   # 웹 화면: http://127.0.0.1:PORT/#t=TOKEN 이 출력되면 그 주소를 엽니다
cargo run -- --port 4311 --data ./data --claude /path/to/claude
cargo run --features desktop --bin karsenia-desktop     # 네이티브 데스크톱 앱(Slint), Linux·macOS·Windows
cargo test --features desktop                           # 모델 호출 없음: 가짜 `claude`가 시나리오를 재생
```

**리눅스에서 Windows용 빌드**(릴리스가 쓰는 방식): 대상 `x86_64-pc-windows-gnu`, C 컴파일러와 링커로 `zig cc`를 씁니다. mingw-w64 대신 하는 작은 스크립트
둘은 [`packaging/windows-build/`](packaging/windows-build/README.md)에 있고, zip은 `packaging/make-windows-zip.sh`가 만듭니다.
**macOS**(Mac에서): `aarch64-apple-darwin`과 `x86_64-apple-darwin`용으로 `cargo build --release --features desktop --bin karsenia-desktop`을 하고 `lipo`로 합칩니다.
`packaging/make-macos-zip.sh`가 `Karsenia.app`(임시 서명)과 zip을 만듭니다.

## 테스트, CI, 릴리스

- `cargo test --features desktop --locked`(약 900개, 임시 폴더의 실제 git과 가짜 `claude`), `node --test tests/ui.test.mjs`(웹 화면의 순수 함수).
  `cargo run --features desktop --example shots -- <폴더>`는 Slint 소프트웨어 렌더러로 데스크톱 창의 화면을 PNG로 그립니다(디스플레이 불필요).
- `.github/workflows/ci.yml`이 push와 pull request마다 리눅스 테스트와 Windows 컴파일 검사를 돌립니다.
- 릴리스는 태그입니다. `Cargo.toml`의 `version`을 올리고 `docs/release-notes/vX.Y.Z.md`를 쓴 뒤 커밋·푸시하고 `git tag -a vX.Y.Z -m … && git push origin vX.Y.Z`를 합니다.
  그러면 `.github/workflows/release.yml`이 테스트를 돌리고, 깨끗한 러너에서 Windows zip(그리고 `macos-build.yml`을 통해 macOS zip)을 빌드해 zip과 체크섬으로
  릴리스를 게시합니다. macOS 문제는 Windows 릴리스를 막지 않습니다. 손으로 실행하면 빌드만 합니다. 서명 키는 어디에도 쓰지 않으며, 프로그램은 발행자 서명이 없습니다.

## 문제 해결

- **"claude를 찾을 수 없음"이거나 채팅이 시작되지 않음.** 터미널에서 `claude --version`을 확인하세요. Windows에서는 `claude.exe`만 씁니다. macOS는 위의 경로와 `TENREC_CLAUDE`를 보세요.
- **Windows SmartScreen이나 보안 제품이 파일을 막음.** 내려받기를 보고, 제품을 우회하려 하지 말고 관리자에게 문의하세요.
- **macOS가 앱을 확인할 수 없다고 함.** 우클릭 → 열기, 또는 시스템 설정 → 개인정보 보호 및 보안 → 그래도 열기.
- **"Karsenia가 이미 실행 중입니다".** 데이터 폴더마다 앱은 하나만 실행됩니다. 열려 있는 창을 쓰거나, 다른 앱을 트레이 아이콘에서 종료하세요(또는 이 앱에 `--data`를 주세요).
- **문제가 생겼을 때.** `<데이터>/logs/desktop.log`를 보내 주세요(앱이 보고한 것과 충돌 내용이 기록됩니다).

## 보안

로컬 전용입니다. 웹 서버는 `127.0.0.1`에만 열리고 `Host`와 `Origin`을 검사하며 토큰이 필요합니다. 데스크톱 앱은 라이브 보기(자체 토큰이 있는 `127.0.0.1`의
읽기 전용 페이지)를 켜지 않으면 수신 포트가 없습니다. 이 앱은 Claude Code를 통해 명령을 실행할 수 있으므로 터미널처럼 다루세요. **샌드박스가 아닙니다.** 신뢰하는
프로젝트만 여세요. 신뢰한 뒤에는 일반 채팅에 프로젝트의 `.claude/settings.json`(훅, `env`)이 적용됩니다. 일반 채팅을 시작하기 전에
프로젝트의 Claude Code 설정 파일 세 개를 확인하고 먼저 묻습니다(프로젝트 확인). 위험을 줄일 뿐 샌드박스는 아닙니다(CLAUDE.md, 스킬,
상위 폴더는 확인하지 않음). 앱은 claude.ai 로그인이나 구독 토큰을 직접 저장하지 않습니다(`claude` 프로그램이 자체 보관). 계정 로그인을
쓰는 게이트웨이는 그 로그인을 입력한 주소로 보내므로 믿을 수 있는 주소에만 쓰세요. 자세한 내용과 한계: [docs/NOTES.md](docs/NOTES.md#security).

## 저장소 구성

`src/` Rust 코어(`claude/` CLI 프로토콜과 프로세스, `session.rs` 채팅 하나, `registry.rs` 모든 채팅, `worktree.rs`, `board.rs`, `server/` 로컬 웹 서버) ·
`src/bin/desktop/` 데스크톱 앱 연결 코드, `slint/` 화면, `src/view/` 화면이 보여 주고 말하는 것(순수 함수, 테스트됨) · `ui/` 웹 화면 ·
`tests/`, `examples/` · `packaging/` zip, 서명 스크립트, 빌드 스크립트 · `.github/workflows/` CI와 릴리스 ·
[`docs/NOTES.md`](docs/NOTES.md) 설계 메모와 알려진 한계 · [`docs/design/board.md`](docs/design/board.md) 보드 설계 ·
[`docs/release-notes/`](docs/release-notes/) 릴리스별 노트.

## 버전

- **0.1.13** — 데스크톱: **프로젝트 폴더 이동**(폴더를 직접 옮긴 뒤 새 위치를 지정), 프로젝트 홈의 **예상 비용**, 이전 대화 글을 가져가는 새 대화로 **Claude·Codex 전환**, **항상 허용 규칙 보기·삭제**. Windows 확인 전입니다.
- **0.1.12** — 0.1.11에서 열리지 않던 웹 화면 아티팩트 미리보기와, 새로 접속하면 프로젝트 이름·고정이 빠지던 문제를 고쳤습니다. 웹 화면에 **Markdown 미리보기**(스크립트와 외부 링크 없음)를 추가했습니다. 데스크톱에는 **프로젝트 홈·설정**(프로젝트의 톱니 버튼)이 생겼습니다. 대화 목록의 필터와 정렬, 이름·고정·보관, 새 대화 기본값, 기억한 신뢰, 그 프로젝트의 보드를 볼 수 있습니다. Windows 확인 전입니다.
- **0.1.11** — 웹 화면 **아티팩트 미리보기**: `html`·`svg`·`mermaid` 코드 블록이나 대화에서 만든 그런 파일을 네트워크가 막힌 샌드박스 프레임에 보여 줍니다. Claude 대화의 **모델 선택칸**이 버전이 붙은 이름, 현재 모델 체크, "더 많은 모델", 노력 단계를 데스크톱과 웹에서 보여 줍니다(새 모델은 `claude update` 후에 나옵니다). 새 대화 기본값을 프로젝트에도 저장합니다. 모델 선택칸과 미리보기는 Windows 확인 전입니다.
- **0.1.10** — **프로젝트**: 같은 폴더의 대화를 프로젝트로 묶어(이름·고정·접기) 데스크톱과 웹 화면 목록에 보이고, Codex 대화는 모든 계정에 나옵니다. 권한 창에서 Claude가 제안한 규칙을 한 번에 적용할 수 있습니다. 아무에게도 묻지 않고 거부된 도구 호출(백그라운드 작업 등)을 채팅에 알려 줍니다. 보드에 백그라운드 작업이 나오며, 그것만 기다리는 대화가 더는 "끝남"으로 보이지 않습니다. 닫힌 도구 카드의 미리보기를 누르면 펼쳐집니다. 사이드바·권한 창·보드 변경은 Windows 확인 전입니다.
- **0.1.9** — **Codex 대화 고도화**: 실행 중인 명령의 출력, 답과 추론 요약을 오는 대로 표시, 모델·추론 강도 선택, 그림 첨부, 샌드박스 밖에서 실행하기 전에 앱에서 묻기(거절이 기본 버튼, 클릭으로만 허용, 대화를 만들 때 켜지 않으면 꺼짐), 네트워크 옵션, 같은 새 대화 폼·머리글 선택·승인 카드를 **웹 화면**에도 추가. 프로젝트 소스 파일의 **의존성 그래프**(JS/TS, Python, Rust, Go, Java/Kotlin, C/C++): 웹 화면 파일 탭에서 그림으로, 데스크톱에서 목록으로 보고, Mermaid로 복사하고, Claude가 읽기 전용 `dependency_graph` 도구로 직접 물을 수 있습니다. Codex 대화(모델·강도·네트워크·승인·그림)와 그래프는 Windows 확인 전입니다.
- **0.1.8** — **Codex**로 도는 대화(데스크톱: 새 대화 폼에서 Codex 계정의 카드를 고름, 읽기 전용 또는 작업 폴더 쓰기 샌드박스, 네트워크 없음, `claude`는 실행되지 않음, 변경 파일의 줄 수 표시), 열린 대화의 권한 모드를 쉬는 중에 머리글에서 바꾸기(모든 확인 건너뛰기로는 바꾸거나 나올 수 없음), 위키를 현재 릴리스에 맞춤. Codex 대화는 Windows 확인 전이고, 첨부·모델 선택·웹 화면에서 만들기는 아직 없습니다.
- **0.1.7** — 채팅에서 Claude가 고친 파일의 오른쪽 패널(데스크톱, 클릭하면 읽기 전용으로 내용 표시), 팀 모드 보조를 얼마나 쓸지(가볍게·균형·꼼꼼하게), 서브에이전트별 호출·토큰·시간(팀 페이지와 라이브 뷰), Windows에서 Python 출력을 UTF-8로 요청해 한글 깨짐 방지(설정에서 끌 수 있음, Windows 실기 확인 전), 내부 정리(동작 변경 없음을 목표).
  **0.1.6** — 라이선스가 다시 MIT(0.1.5만 GPL-3.0-only), 백그라운드 작업마다 중지 버튼(데스크톱·웹), 서브에이전트 카드에 토큰과 컨텍스트 크기 표시, 더 튼튼한 채팅(열린 도구 호출 정리, 거부된 모델 포기, 전달된 권한 답만 기록), 구버전 Claude Code(2.0.0부터 실측)에서도 채팅 시작.
  **0.1.5** — 라이선스: 이 버전만 GPL-3.0-only(이후 소스 코드는 다시 MIT). 제3자 고지, `SECURITY.md`, `CONTRIBUTING.md`, Windows 프로그램에 이름과 버전 정보.
  **0.1.4** — macOS 앱(실험적), CI가 빌드. **0.1.3** — 보드, 프로젝트별 폼 기본값, 보관, 프로젝트 신뢰, 계정 선택 상자 하나, 채팅 헤더의 더 보기 메뉴,
  GitHub Actions가 만드는 Windows zip. (0.1.2는 릴리스되지 않았습니다.)
- **0.1.1** — Karsenia라는 이름과 새 아이콘, "/" 메뉴, 프로젝트 확인, 예산이 있는 사용량·비용, 제공자 헤더와 게이트웨이.
- **0.1.0** — 처음 공개한 빌드(이름은 Tenrec).

## 라이선스

Karsenia 자체 소스 코드는 **MIT**입니다([LICENSE](LICENSE)). 데스크톱 앱은 [Slint](https://slint.dev)로 만들며 Slint는 Royalty-free Desktop License로 씁니다
(이 라이선스가 요구하는 표시는 설정 → 정보의 "Slint로 만들었습니다" 상자입니다). 제3자 크레이트는 MIT, Apache-2.0 등입니다(목록은
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)). 글꼴(Pretendard, JetBrains Mono)은 SIL Open Font License이고 별도 파일로 들어 있으며 전문은 `ui/vendor/`에 있습니다.
각 릴리스의 소스는 이 저장소의 해당 태그입니다. 0.1.5만 GPL-3.0-only(Slint의 GPLv3 선택지)로 공개됐고 그 릴리스는 공개된 그대로 남으며, 그 이후 소스 코드는 다시 MIT입니다.
기여는 MIT 라이선스로 받습니다([CONTRIBUTING.md](CONTRIBUTING.md)). 보안 문제 제보: [SECURITY.md](SECURITY.md).
