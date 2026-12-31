# 26. 용어집

## 한눈에

- Karsenia 문서와 화면에 나오는 용어를 가나다·ABC 구분 없이 **주제별**로 모았습니다. 각 줄 끝에 자세히 설명하는 페이지가 링크되어 있습니다.
- 화면의 한국어/영어 표기는 **굵게**, 영어 표기는 괄호에 적었습니다. 코드에서 확인한 사실만 적었고 확인하지 못한 것은 그렇게 적었습니다.
- 먼저 찾을 곳: [채팅과 작업 단위](#1-채팅과-작업-단위) · [계정과 제공자](#2-계정과-제공자) · [권한과 안전](#3-권한과-안전) · [워크벤치와 팀](#4-워크벤치와-팀) · [메모리, 스킬, 검색](#5-메모리-스킬-검색) · [사용량과 비용](#6-사용량과-비용) · [슬래시 명령](#7-슬래시-명령과-단축키) · [Git과 worktree](#8-git과-worktree) · [화면과 서버](#9-화면과-서버) · [데이터와 파일](#10-데이터와-파일) · [배포와 라이선스](#11-배포-서명-라이선스)

## 1. 채팅과 작업 단위

| 용어 | 뜻 | 자세히 |
|---|---|---|
| **claude** / Claude Code | Anthropic의 명령줄 프로그램. Karsenia는 이것을 헤드리스로 실행해 채팅 화면을 입혀 줍니다. 명령을 실제로 실행하는 것은 이 프로그램입니다. 따로 설치하고 로그인해야 합니다. | [1. 설치와 첫 실행](01-Install-and-First-Run) |
| 헤드리스(headless) / `stream-json` | `claude`를 화면 없이 `--input-format stream-json --output-format stream-json`으로 띄워 줄 단위 JSON 이벤트로 주고받는 방식. | [3. 채팅 화면](03-Chat-Screen) |
| **대화**(chat, 세션) | 한 프로젝트 폴더에서 `claude` 프로세스 하나로 이어 가는 대화. 앱은 채팅마다 meta 파일과 이벤트 로그를 저장하고, 재시작 뒤 `--resume`으로 이어 갑니다. 화면의 **대화**(Chats)는 이 목록과 열린 채팅을 가리키기도 합니다. | [3. 채팅 화면](03-Chat-Screen) |
| 턴(turn) | 메시지를 보내고 `claude`가 답을 끝낼 때까지의 한 번의 주고받기. 턴이 진행 중이면 상태가 **작업 중**(working)입니다. | [3. 채팅 화면](03-Chat-Screen) |
| Claude 세션(session id) | `claude`가 자기 쪽에 저장하는 대화 기록의 id. `--resume <id>`로 이어 갈 때 씁니다. 앱의 채팅 id(`sid`)와는 다릅니다. | [11. 검색과 가져오기](11-Search-and-Import) |
| 프로젝트(project) | 채팅이 일하는 폴더. 메모와 스킬은 프로젝트 단위로 분류됩니다. worktree 채팅은 만들어 온 원본 폴더의 프로젝트로 칩니다. | [2. 새 대화](02-New-Chat) |
| 프로젝트 키(project key) | 메모·기본값·신뢰를 어느 프로젝트에 묶을지 정하는 폴더 경로(Windows의 `\\?\` 접두어는 뺌). | [9. 메모리](09-Memory) |
| 최근 프로젝트(Recent projects) | 새 대화 폼의 폴더 칸 아래에 보이는, 최근 채팅을 만든 폴더 여덟 곳. 채팅 기록에서 계산하며 따로 저장하지 않습니다. | [2. 새 대화](02-New-Chat) |
| 프로젝트별 폼 기본값(project defaults) | 폴더마다 지난번의 모델·권한 모드·계정·worktree 선택을 새 대화 폼에 채워 주는 기능. `bypassPermissions`와 제공자·컨테이너 채팅은 기억하지 않습니다. | [2. 새 대화](02-New-Chat) |
| 도구 카드(tool card) | 채팅 화면에서 Claude의 도구 호출 하나(입력과 결과)를 보여 주는 카드. | [3. 채팅 화면](03-Chat-Screen) |
| 생각(thinking) | 모델이 생각하는 동안 보이는 줄. CLI가 생각 본문을 비워 보내면 시간과 "(숨김)"만 보입니다. | [3. 채팅 화면](03-Chat-Screen) |
| **보관**(archive) | 채팅을 삭제하지 않고 목록에서 치워 두는 기능. 작업 중이거나 질문이 대기 중이면 거부되고, 보관된 채팅에 메시지를 보내면 되살아납니다. | [3. 채팅 화면](03-Chat-Screen) |
| **텍스트로 보기**(View as text) | 채팅 전체를 선택·복사할 수 있는 하나의 글로 보여 주는 화면. | [3. 채팅 화면](03-Chat-Screen) |
| **디버그**(Debug) | `claude`가 마지막으로 어떻게 시작되었고 무슨 일이 있었는지 보여 주는 화면. **API 로그 기록** 스위치가 있습니다. | [19. 설정](19-Settings) |
| **계정 전환**(Switch account, handover) | 같은 대화와 같은 Claude 세션을 다른 계정에서 이어 가는 **새 채팅**을 만드는 기능. 원래 채팅은 그대로 남고 세션 기록이 그 계정 폴더로 복사됩니다. | [5. 계정](05-Accounts) |
| 가져오기(import) / **CLI 세션** | 터미널의 `claude`가 남긴 세션을 불러와 앱 채팅으로 만드는 기능. 첫 메시지를 보낼 때 `--resume`으로 이어집니다. | [11. 검색과 가져오기](11-Search-and-Import) |
| 이어 하기(resume) | 앱을 다시 켠 뒤 채팅의 `claude`를 `--resume`으로 다시 시작해 이전 대화를 이어 가는 것. 기록이 없으면 새 대화로 시작하고 알립니다. | [3. 채팅 화면](03-Chat-Screen) |
| 백그라운드 작업(background job) | 채팅이 기다리는 동안 도는 작업. 채팅은 멈춘 것이 아니라 기다리는 중이며 끝나면 이어서 진행합니다. | [3. 채팅 화면](03-Chat-Screen) |
| 중단(interrupt, **중단**/Stop) | 진행 중인 턴을 멈추게 하는 제어 요청. 턴은 `error_during_execution`으로 끝납니다. | [3. 채팅 화면](03-Chat-Screen) |
| 첨부(attachment) | 메시지에 붙이는 이미지(png, jpeg, gif, webp, 장당 5MB, 최대 5장)와 파일. | [3. 채팅 화면](03-Chat-Screen) |
| 제어 요청(control request) | 앱이 `claude`에 보내는 `set_model`, `set_permission_mode`, `stop_task` 같은 요청. 각각 최대 5초를 기다리고 실패하면 재시작으로 대신합니다. | [20. 단축키와 명령](20-Shortcuts-and-Commands) |

## 2. 계정과 제공자

| 용어 | 뜻 | 자세히 |
|---|---|---|
| **계정**(account) | 서로 다른 `claude` 로그인(개인용·업무용 등). 계정마다 설정 폴더, 메모, 스킬, 검색 색인, 사용 한도가 따로입니다. 최대 8개. **분리이지 격리가 아닙니다.** | [5. 계정](05-Accounts) |
| **기본 계정**(Default account) | `claude`가 이미 가진 로그인(`~/.claude`). 계정을 추가하기 전의 모든 채팅이 속합니다. | [5. 계정](05-Accounts) |
| **계정 컨텍스트**(ACCOUNT CONTEXT) | 사이드바 위쪽의 계정 선택 상자. 메모리·스킬·검색·사용량 칩·새 대화가 쓰는 계정을 정합니다. 다른 계정에서 승인 대기는 `⚠ n`, 작업 중은 `●`로 알려 줍니다. | [5. 계정](05-Accounts) |
| 영역(realm) | 한 계정의 파일(메모, 스킬, 색인)과 작업자를 묶는 내부 단위. 한 계정의 영역으로는 다른 계정의 파일에 닿을 길이 없게 만들어져 있습니다. | [5. 계정](05-Accounts) |
| Codex 계정 | `codex` 프로그램의 로그인을 담는 계정 종류. 로그인 상태를 확인하고, 이 계정으로 `codex`로만 도는 대화를 만들 수 있습니다(데스크톱 창). | [5. 계정](05-Accounts) |
| **모델 제공자**(provider, Model providers) | 내 계정 대신 새 대화를 보낼 Anthropic 호환 주소(게이트웨이, 회사 프록시, 로컬 서버)와 그 키. 제공자는 대화 전체를 봅니다. | [6. 제공자와 게이트웨이](06-Providers-and-Gateways) |
| 게이트웨이(gateway) | 요청을 대신 받아 Anthropic으로 전달하는 중간 서버. 앱에서는 보통 **계정 로그인** 방식 제공자를 가리킵니다. | [6. 제공자와 게이트웨이](06-Providers-and-Gateways) |
| **계정 로그인**(Account login) | 제공자의 키 전송 방식 하나. 그 계정의 로그인 토큰이 **제공자 주소로 전송됩니다.** 채팅은 그 계정에 속하고 머리글에서 게이트웨이를 켜고 끌 수 있습니다. | [6. 제공자와 게이트웨이](06-Providers-and-Gateways) |
| 키를 보내는 방식(Bearer / x-api-key / 헤더만) | 제공자의 키를 `Authorization: Bearer`, `x-api-key` 헤더, 또는 요청 헤더 줄의 `{key}` 자리에만 넣는 방식. | [6. 제공자와 게이트웨이](06-Providers-and-Gateways) |
| 요청 헤더(request headers) | 제공자에 붙일 추가 헤더(`이름: 값`, 최대 8줄, `{key}`가 키 자리). `Authorization`, `x-api-key`, `Host`, `Content-Type`은 거부됩니다. | [6. 제공자와 게이트웨이](06-Providers-and-Gateways) |
| 컨테이너(container, 실험) | 제공자 채팅의 `claude`를 docker/podman 안에서 실행하는 옵션. 실제 docker로 실행해 본 적이 없고 Windows에서는 꺼져 있습니다. | [6. 제공자와 게이트웨이](06-Providers-and-Gateways) |
| `chatcfg` | 키를 가진 제공자 채팅과 컨테이너 채팅이 쓰는 채팅 전용 설정 폴더(`<데이터>/chatcfg/<채팅 id>`). 채팅을 삭제해도 지워지지 않습니다. | [22. 데이터와 개인정보](22-Data-and-Privacy) |

## 3. 권한과 안전

| 용어 | 뜻 | 자세히 |
|---|---|---|
| **권한 요청**(permission request) | Claude Code가 묻기로 한 도구 호출이 앱에 도착해 클릭을 기다리는 카드/창. 시간 초과도 자동 허용도 없고 답은 보인 그 요청에만 묶입니다. | [4. 권한과 프로젝트 확인](04-Permissions-and-Project-Check) |
| **이번만 허용**(Allow once) | 그 한 번의 호출만 허용. 권한 창에서 `Enter`입니다. | [4. 권한과 프로젝트 확인](04-Permissions-and-Project-Check) |
| **이번 실행 동안 허용**(session rule) | Claude가 제안한 규칙에서 앱이 만든 규칙을 그 `claude` 프로세스가 끝날 때까지 기억시키는 선택. 앱을 재시작해도 남는지는 확인하지 못했습니다. | [4. 권한과 프로젝트 확인](04-Permissions-and-Project-Check) |
| **이 프로젝트에서 항상 허용**(always allow) | Claude Code가 `.claude/settings.local.json`에 규칙을 쓰게 하는 선택. 데스크톱 앱의 프로젝트 홈 → 설정에서 지울 수 있습니다. 제공자·컨테이너 채팅에서는 제공하지 않습니다. | [4. 권한과 프로젝트 확인](04-Permissions-and-Project-Check) |
| 권한 모드(permission mode) | 채팅을 만들 때 고르는 Claude Code의 권한 방식. 만든 뒤에는 데스크톱 창 머리글의 권한 상자로 바꿀 수 있고(모든 확인 건너뛰기는 만들 때만), 머리글에 배지로 보입니다. 아래 여섯 개가 있습니다. | [2. 새 대화](02-New-Chat) |
| `default` | 읽기만 묻지 않고 실행하고 나머지는 묻는 기본 모드. | [2. 새 대화](02-New-Chat) |
| `acceptEdits` | 읽기, 파일 편집, `mkdir`/`touch`/`mv`/`cp`를 묻지 않고 실행. | [2. 새 대화](02-New-Chat) |
| `plan` | 읽기 전용 계획 모드. | [2. 새 대화](02-New-Chat) |
| `auto` | 분류기가 행동마다 검토하는 모드. 지원하는 모델·요금제에서만 동작하고 아니면 `default`처럼 동작합니다. | [2. 새 대화](02-New-Chat) |
| `dontAsk` | 미리 허용된 도구만 실행하고 나머지는 묻지 않고 거부. | [2. 새 대화](02-New-Chat) |
| `bypassPermissions`(우회, bypass) | 모든 확인을 건너뛰는 모드. 선택할 때 확인 창이 한 번 더 뜨고, 붉은 배지가 붙으며, 루트로는 거부되고, 폼이 기억하지 않습니다. | [4. 권한과 프로젝트 확인](04-Permissions-and-Project-Check) |
| **프로젝트 확인**(project check) | 일반 채팅이 시작되기 전에 프로젝트의 `.claude/settings.json`, `.claude/settings.local.json`, `.mcp.json`을 읽어 훅, 위험한 `env`, 넓은 허용 규칙, 플러그인, MCP 서버가 있으면 먼저 묻는 확인. 샌드박스가 아닙니다. | [4. 권한과 프로젝트 확인](04-Permissions-and-Project-Check) |
| **프로젝트 신뢰**(trust) | 프로젝트 확인 카드에서 **신뢰**를 골라 보여 준 설정을 받아들이는 것. **기억**을 고르면 계정·프로젝트별로 같은 설정일 때 다시 묻지 않습니다. worktree 채팅은 매번 묻습니다. | [4. 권한과 프로젝트 확인](04-Permissions-and-Project-Check) |
| **프로젝트 설정 없이 시작**(start without) | 그 채팅을 `--setting-sources user`로 시작해 프로젝트의 설정과 `CLAUDE.md`를 읽지 않게 하는 선택. | [4. 권한과 프로젝트 확인](04-Permissions-and-Project-Check) |
| 해시(hash) | 설정의 위험한 부분의 지문. 짧은 해시(FNV-64)와 SHA-256 두 가지가 있고 기억된 신뢰는 둘 다 맞아야 합니다. 값은 화면에 보이지 않습니다. | [23. 보안](23-Security) |
| 가드(guard) | 앱이 채팅의 `claude`에 `PreToolUse` 훅으로 붙이는 위험 호출 검사기. 묻기(`ask`)나 거부(`deny`)만 하고 허용은 하지 않습니다. | [14. 팀 워크벤치](14-Team-Workbench) |
| 가드 단계(guard level) | **꺼짐 / 관대 / 균형 / 엄격**. 기본은 균형입니다. **일시정지**하면 낮은 위험이 아닌 호출을 모두 묻습니다. | [14. 팀 워크벤치](14-Team-Workbench) |
| 훅(hook) | 도구 호출 전후 등에 Claude Code가 실행하는 프로그램. 앱의 가드(`guard`)와 정지 게이트(`stop-gate`)가 훅입니다. 프로젝트의 훅은 프로젝트 확인이 살펴봅니다. | [23. 보안](23-Security) |
| 샌드박스(sandbox) | 프로그램이 할 수 있는 일을 격리해 제한하는 장치. **Karsenia는 샌드박스가 아닙니다.** | [23. 보안](23-Security) |
| git 설정 감시(git settings watch) | worktree 채팅을 만들 때 프로젝트의 프로그램 실행형 git 설정 지문을 저장하고, 달라지면 `config_changed`로 멈춰 사용자가 보여 준 그대로 수락해야 계속하는 장치. | [18. worktree](18-Worktrees) |
| 비밀값 가리기(마스킹/redact) | 라이브 보기, 제공자 키, 디버그 화면 등에서 키·토큰 형식을 `***` 등으로 바꾸는 것. 패턴 목록이라 완벽하지 않습니다. | [22. 데이터와 개인정보](22-Data-and-Privacy) |

## 4. 워크벤치와 팀

| 용어 | 뜻 | 자세히 |
|---|---|---|
| **워크벤치**(workbench) | 채팅별로 목표, 제약, 완료 조건, 핀, 가드 규칙, 팀 모드를 보관하고 모델에게 넘기는 앱 내장 기능. 데스크톱 앱에서는 항상 켜져 있습니다. | [14. 팀 워크벤치](14-Team-Workbench) |
| SmartWorkbench | 앱이 만들어진 계기가 된 Claude Code 플러그인. 데스크톱 앱 채팅에서는 꺼지고 내장 워크벤치가 대신합니다. 플러그인 명령은 `/swb …`. | [14. 팀 워크벤치](14-Team-Workbench) |
| **작업 계약**(contract, Task contract) | 한 채팅의 목표, 제약, 하지 않을 것, 완료 조건의 묶음. **잠그면** 매 메시지에 모델만 보이는 블록으로 붙고 편집할 수 없습니다. 잠그려면 목표가 필요합니다. | [14. 팀 워크벤치](14-Team-Workbench) |
| **핀**(pin, 워크벤치) | 메모 또는 프로젝트 안 파일(줄 범위 가능)을 고정해 모델에게 보여 주는 항목. 잠금과 무관합니다. 비밀이 들어 있을 법한 파일은 고정하지 않습니다. (메모리의 **고정**도 별도로 있습니다.) | [14. 팀 워크벤치](14-Team-Workbench) |
| **완료 조건**(done condition) | "테스트 통과"처럼 끝났다고 말할 기준. 검사 종류(test, build, typecheck, lint, ci)에 묶거나 **수동**으로 표시합니다. | [14. 팀 워크벤치](14-Team-Workbench) |
| 정지 게이트(stop gate) | 미충족 조건이 있으면 모델의 멈춤을 한 번 막는 선택 기능(잠근 계약에서만, 막을 때마다 모델이 한 턴 더 씀). | [14. 팀 워크벤치](14-Team-Workbench) |
| **팀 모드**(team mode) | 탐색 담당 explorer와 설계·검토 담당 advisor 서브 에이전트를 쓰는 모드. 역할마다 모델과 effort를 고릅니다. | [14. 팀 워크벤치](14-Team-Workbench) |
| 서브 에이전트(sub-agent) | 메인 채팅이 일부 일을 맡기는 보조 에이전트(`Agent`/`Task` 호출). 화면에서는 그 도구 카드 안에 들어가 보입니다. 역할 태그로 `advisor`, `explorer`가 있습니다. | [14. 팀 워크벤치](14-Team-Workbench) |
| **라이브 보기**(Live view) | 채팅이 하는 일을 보여 주는 읽기 전용 로컬 웹 화면. 별도 서버와 토큰을 쓰며 앱을 끝내면 꺼집니다. | [15. 라이브 보기](15-Live-View) |
| **VHDB** | 과거 결정과 가드를 기록하는 플러그인. 앱의 VHDB 페이지는 플러그인이 프로젝트의 git 폴더에 남긴 것을 **읽기만** 합니다. 스위치는 채팅의 `/vhdb:on` 등으로 바꿉니다. | [16. VHDB](16-VHDB) |
| **보드**(board) | 모든 계정의 채팅을 한 줄씩 보여 주는 읽기 전용 표(`Alt+8`). 승인·병합·삭제를 하지 않습니다. | [17. 보드](17-Board) |
| 신호(signal, **이상 신호**) | 보드가 한 줄에 붙이는 "살펴볼 것" 표시: 같은 호출 반복, 수정한 파일 수, 가드 차단, 오래 걸림(10분 이상), 직전 턴 실패, 컨텍스트 부족. | [17. 보드](17-Board) |
| 컨텍스트(ctx, context window) | 모델이 한 번에 볼 수 있는 대화의 양. 헤더의 **토큰** 표시가 차오르는 정도로 보이며 70%·80%·90%부터 색이 바뀝니다. | [3. 채팅 화면](03-Chat-Screen) |

## 5. 메모리, 스킬, 검색

| 용어 | 뜻 | 자세히 |
|---|---|---|
| **메모**(note) | 채팅 사이에 앱이 보관하는 짧은 글(최대 300자). 프로젝트에 관한 것과 **나에 대한 것** 두 종류가 있고 출처는 나, Claude(승인한 도구), 자동 저장입니다. | [9. 메모리](09-Memory) |
| 회상(recall) | 새로 시작하거나 이어 하는 채팅에 메모를 최대 20개·2KB 담은 파일(`0600`)을 시스템 프롬프트에 덧붙여 주는 것. 배경 사실로 표시되고 명령이 아닙니다. | [9. 메모리](09-Memory) |
| **자동 저장**(Auto-save) | 한 턴이 잘 끝난 뒤 별도의 작은 `claude` 실행이 **내가 쓴 메시지만** 읽고 메모를 최대 3개 제안하는 기능. 기본 꺼짐. 하루 40회까지. | [9. 메모리](09-Memory) |
| 대기 중인 메모(pending) | Claude나 자동 저장이 만들었고 명령처럼 보이거나 "나에 대한" 메모라서 내 승인을 기다리는 메모. 승인 전에는 채팅에 주지 않습니다. | [9. 메모리](09-Memory) |
| **스킬**(skill) | Claude가 해당될 때 따르는 절차(`SKILL.md`). Claude에게 주는 지시이므로 앱은 스스로 켜지 않고 전문을 읽고 승인해야 합니다. | [10. 스킬](10-Skills) |
| 스킬 제안(proposal) | 내가 누르거나 자동으로 만들어진 새 스킬(또는 개선안). 항상 승인을 기다립니다. | [10. 스킬](10-Skills) |
| 위험 보고서(risk report) | 스킬 본문을 패턴으로 검사한 결과. **차단**이 있으면 승인할 수 없고 **경고**는 "읽었습니다"를 체크해야 합니다. | [10. 스킬](10-Skills) |
| 버전 기록·롤백(history, rollback) | 승인된 스킬의 이전 버전(최근 5개)을 보고 옛 버전을 새 버전으로 복사해 되돌리는 기능. 기록은 늘어나기만 합니다. | [10. 스킬](10-Skills) |
| 검색 색인(index, FTS) | 모든 채팅 로그를 SQLite FTS5(전문 검색)로 만든 `index.sqlite`. 로그의 캐시라 지워도 다시 만듭니다. 사이드바 검색이 씁니다. | [11. 검색과 가져오기](11-Search-and-Import) |
| `search_history` | Claude가 호출할 수 있는 앱의 도구. 그 채팅의 **프로젝트 폴더** 안에서만 최대 6개의 짧은 발췌를 돌려줍니다. 권한 창이 먼저 묻습니다. | [11. 검색과 가져오기](11-Search-and-Import) |
| MCP | Model Context Protocol. `claude`가 외부 도구를 부르는 방식. 앱은 `tenrec mcp`(stdio)를 채팅마다 MCP 서버로 붙여 `search_history`, `memory_search`, `memory_save`를 줍니다. | [9. 메모리](09-Memory) |
| 플러그인(plug-in) | Claude Code의 확장(SmartWorkbench, VHDB 등). 설치는 앱이 아니라 `claude`가 합니다. 웹 화면에서만 다른 계정에 플러그인을 설치하는 단추가 있습니다. | [5. 계정](05-Accounts) |
| 실행 폴더 `run/` | 채팅 프로세스가 사는 동안만 있는 임시 파일(메모 파일, 스킬 폴더, MCP 설정)을 두는 곳. | [22. 데이터와 개인정보](22-Data-and-Privacy) |

## 6. 사용량과 비용

| 용어 | 뜻 | 자세히 |
|---|---|---|
| 한도 창(window, **5시간**/**주간**) | 계정에 걸린 사용 한도의 기간 단위. 5시간 창, 주간 창, 모델별 주간 창(Opus, Sonnet 등), 초과 사용 창이 있고 각각 막대와 퍼센트와 초기화 시각이 보입니다. | [7. 사용량·비용·예산](07-Usage-Cost-Budgets) |
| 사용 한도(usage limits) | `claude`가 실행 중 알려 주는 값(`rate_limit_event`)과, 새로 고침 시 `claude -p /usage`의 답(모델 호출·비용 없음)으로 보여 주는 한도 수치. 마지막 턴만큼만 최신입니다. | [7. 사용량·비용·예산](07-Usage-Cost-Budgets) |
| 추정(estimate) | Claude Code가 계산한 비용 값. 구독 요금제에서는 같은 사용량을 API 가격으로 환산한 값이며 **실제 청구액이 아닙니다.** | [7. 사용량·비용·예산](07-Usage-Cost-Budgets) |
| **비용 예산**(Cost budget) | 모든 계정·제공자를 합친 하루/한 달 상한(추정 USD). 도달하면 알림만 하고 막지 않습니다. 0 초과 100000 이하. | [19. 설정](19-Settings) |
| 토큰(token) | 모델이 읽고 쓰는 글의 단위. 헤더의 **토큰**/**예상 비용**은 마지막 결과의 값입니다. (웹 서버의 인증 **토큰**과는 다른 말입니다.) | [3. 채팅 화면](03-Chat-Screen) |
| 비용 장부(cost ledger, `costs.json`) | 날짜별·계정/제공자별 비용 차이의 합계 숫자. 채팅 글은 없습니다. | [22. 데이터와 개인정보](22-Data-and-Privacy) |

## 7. 슬래시 명령과 단축키

| 용어 | 뜻 | 자세히 |
|---|---|---|
| 슬래시 명령(slash command) | `/`로 시작하는 명령(`/compact`, 스킬, 플러그인 명령). 메시지가 그 명령 하나뿐일 때만 `claude`가 명령으로 실행합니다. | [20. 단축키와 명령](20-Shortcuts-and-Commands) |
| "/" 메뉴 | 입력창에 `/`를 치거나 **/ 명령** 버튼을 누르면 열리는 명령 목록(데스크톱 앱만). | [20. 단축키와 명령](20-Shortcuts-and-Commands) |
| 내장 명령(built-in) | `/compact`, `/context`, `/cost`, `/usage`, `/model`, `/clear` 여섯 개. `/model 이름`만 앱이 직접 처리합니다. | [20. 단축키와 명령](20-Shortcuts-and-Commands) |
| 단독으로 보내기(sent alone) | 명령인 메시지에는 워크벤치 블록을 붙이지 않는 규칙. Claude Code는 메시지의 마지막 글 블록만 입력으로 보기 때문입니다. | [20. 단축키와 명령](20-Shortcuts-and-Commands) |
| **명령 팔레트**(command palette) | `Ctrl+K`로 여는 명령 검색창. 페이지 이동, 새 대화, 설정, 테마, 알림 켜고 끄기. | [20. 단축키와 명령](20-Shortcuts-and-Commands) |
| `/compact` | 대화를 요약해 컨텍스트를 줄이는 명령. | [20. 단축키와 명령](20-Shortcuts-and-Commands) |
| `/clear` | 모델이 보는 맥락을 비우고 새로 시작하는 명령. 확인 창이 먼저 뜹니다. | [20. 단축키와 명령](20-Shortcuts-and-Commands) |
| `/model` | 이 대화의 모델을 바꾸는 명령. 턴 사이에만 되고 가능하면 제어 요청으로 그 자리에서 바꿉니다. | [20. 단축키와 명령](20-Shortcuts-and-Commands) |

## 8. Git과 worktree

| 용어 | 뜻 | 자세히 |
|---|---|---|
| **worktree**(작업 트리) | 같은 git 저장소의 다른 작업 폴더. 새 대화의 **별도 작업 트리에서 시작 (새 git 브랜치)**(Start in an isolated worktree)를 켜면 채팅이 `~/tenrec-worktrees/…`에 만든 worktree에서 일해 다른 채팅과 파일이 섞이지 않습니다. | [18. worktree](18-Worktrees) |
| 브랜치 `tenrec/<id>` | worktree 채팅이 쓰는 새 브랜치(채팅 id가 이름). 이름은 앱의 옛 이름을 유지한 것입니다. | [18. worktree](18-Worktrees) |
| `worktree_root` | worktree를 만드는 위치를 정하는 `settings.json` 키. 없으면 `~/tenrec-worktrees`. | [19. 설정](19-Settings) |
| **병합 점검**(merge check) | worktree 변경이 원래 브랜치에 합쳐질 수 있는지 파일을 바꾸지 않고 확인하는 버튼. 충돌, 미커밋, 뒤처짐 등을 보여 줍니다. | [18. worktree](18-Worktrees) |
| **정리**(clean up) | worktree 폴더를 `git worktree remove`로 지우고 조건이 맞으면 브랜치도 지우는 것. 채팅은 읽기 전용으로 남습니다. | [18. worktree](18-Worktrees) |
| `config_changed` | 감시 중인 git 설정이 바뀌었다는 상태. 사용자가 수락하기 전에는 아무것도 실행하지 않습니다. | [18. worktree](18-Worktrees) |

## 9. 화면과 서버

| 용어 | 뜻 | 자세히 |
|---|---|---|
| `karsenia-desktop` | Slint로 그린 네이티브 데스크톱 앱(Linux, macOS, Windows). 라이브 보기를 켜지 않으면 네트워크 수신 포트가 없습니다. | [1. 설치와 첫 실행](01-Install-and-First-Run) |
| `tenrec` | 로컬 웹 서버 프로그램(옛 이름 유지). 브라우저로 쓰는 웹 화면. | [21. 웹 화면](21-Web-UI) |
| Slint | 데스크톱 앱 화면을 그리는 UI 툴킷. Royalty-free Desktop License로 사용합니다. | [23. 보안](23-Security) |
| 토큰(서버 인증) | 웹 서버/라이브 보기가 실행마다 새로 만드는 비밀값. 주소의 `#t=` 뒤에 있고 HTTP로 가지 않습니다. | [21. 웹 화면](21-Web-UI) |
| `Host`/`Origin` 검사 | 요청 주소가 서버 자신의 것(`127.0.0.1` 또는 `localhost`와 그 포트)이어야만 통과하게 하는 검사. 다른 사이트의 요청과 DNS 재바인딩을 막습니다. | [21. 웹 화면](21-Web-UI) |
| WebSocket / op | 웹 화면과 서버가 JSON으로 대화하는 통로. 클라이언트가 `{"op": …}`를 보내면 서버가 `{"v":1,"kind": …}`를 돌려줍니다. | [21. 웹 화면](21-Web-UI) |
| 트레이(tray) | Windows 알림 영역 아이콘. 창을 닫으면 숨기고 앱은 계속 돌며 메뉴에 **열기**, **종료**가 있습니다. macOS에는 없음. | [8. 알림과 트레이](08-Notifications-and-Tray) |
| 알림(notification) | 승인 대기, 작업 완료(15초 이상 걸린 턴), 오류 종료, 예산 도달을 알리는 고정 문구의 데스크톱 알림. macOS에는 없음. | [8. 알림과 트레이](08-Notifications-and-Tray) |
| 테마(theme) | **다크**(기본), **라이트**, **시스템**(앱 시작 때의 운영체제 설정). | [19. 설정](19-Settings) |
| **글자 크기**(zoom) | 창 전체를 80~160%로 확대·축소(`Ctrl+=`, `Ctrl+-`, `Ctrl+0`). | [19. 설정](19-Settings) |
| 예약 작업(scheduled task) | 정해진 시각이나 간격에 앱이 `claude -p`로 실행하는 작업(**파일**: 읽기 전용 / **웹**: 나열한 사이트). 앱이 켜져 있는 동안만 실행되고 사람이 답할 권한 요청이 없으므로 쓰기·명령은 불가능합니다. | [12. 예약](12-Schedule) |
| 프로파일(profile, 파일/웹) | 예약 작업이 쓸 수 있는 도구 묶음. 파일은 `Read`/`Grep`/`Glob`, 웹은 `WebFetch`(나열한 사이트만)와 `WebSearch`. 둘은 섞이지 않습니다. | [12. 예약](12-Schedule) |
| 터미널(terminal) | 채팅 프로젝트 폴더에서 열리는 셸. `--terminal`/`TENREC_TERMINAL=1`로만 켜지고 Windows에서는 꺼져 있습니다. 샌드박스가 아닙니다. | [13. 파일](13-Files) |
| 편집기 충돌(conflict) | 파일을 열어 둔 사이 디스크의 파일이 바뀐 경우. 저장하지 않고 차이를 보여 주며 디스크 버전을 불러오거나 덮어쓸지 고릅니다. | [13. 파일](13-Files) |
| 휴지통(`.tenrec-trash`) | 파일 편집기에서 지운 항목이 옮겨지는 프로젝트 안 폴더. 복원할 수 있지만 프로젝트의 채팅이 읽을 수 있습니다. | [13. 파일](13-Files) |

## 10. 데이터와 파일

| 용어 | 뜻 | 자세히 |
|---|---|---|
| **데이터 폴더**(data folder) | 채팅, 메모, 설정, 로그를 저장하는 폴더. 기본 `~/.local/share/tenrec`(Windows는 `%USERPROFILE%\.local\share\tenrec`). 한 폴더에 앱은 하나만 실행됩니다. | [22. 데이터와 개인정보](22-Data-and-Privacy) |
| 데이터 폴더 변수 | 데이터 폴더를 바꾸는 `--data`, `TENREC_DATA`(옛 이름 `SWB_APP_DATA`). 관련 변수: `TENREC_CLAUDE`(`claude` 경로), `TENREC_TERMINAL=1`(터미널), `TENREC_UI_DIR`(웹 화면 파일을 디스크에서), `TENREC_CODEX`(`codex` 경로). | [22. 데이터와 개인정보](22-Data-and-Privacy) |
| `settings.json` / `desktop.json` | 앱 설정 / 데스크톱 창이 기억하는 값. 둘 다 `0600`. 키 목록은 설정 문서에 있습니다. | [19. 설정](19-Settings) |
| 이벤트 로그(`<sid>.jsonl`) | 채팅의 모든 이벤트를 한 줄씩 저장한 파일. 가장 민감한 파일이며 제공자 키 외에는 가공하지 않습니다. | [22. 데이터와 개인정보](22-Data-and-Privacy) |
| `0600` / `0700` | Linux·macOS에서 파일은 나만 읽고 쓰기, 폴더는 나만 접근. Windows에서는 설정하지 않고 사용자 프로필 안에 두게 합니다. | [22. 데이터와 개인정보](22-Data-and-Privacy) |
| `.broken` | 읽을 수 없는 원본 데이터 파일(메모, 기본값 등)을 이름을 바꿔 보관한 것. | [22. 데이터와 개인정보](22-Data-and-Privacy) |
| 원자적 저장(atomic write) | 임시 파일에 다 쓰고 이름을 바꿔 덮어써서 읽는 쪽이 반쯤 쓴 파일을 보지 않게 하는 방식. | [22. 데이터와 개인정보](22-Data-and-Privacy) |
| `desktop.log` | 데스크톱 앱이 보고한 것과 충돌을 적는 `<데이터>/logs/desktop.log`. 문제가 생기면 이 파일을 보냅니다. | [24. 문제 해결](24-Troubleshooting) |

## 11. 배포, 서명, 라이선스

| 용어 | 뜻 | 자세히 |
|---|---|---|
| `.sha256` | 릴리스 zip 옆의 체크섬 파일. 풀기 전에 `sha256sum -c`(Mac은 `shasum -a 256 -c`)로 확인합니다. | [23. 보안](23-Security) |
| 서명되지 않음(unsigned) | Windows 프로그램에 발행자 서명이 없는 상태. SmartScreen이나 회사 보안 제품이 경고할 수 있습니다. 회사 제품을 우회하지 말고 관리자에게 허용을 요청합니다. | [23. 보안](23-Security) |
| SignPath | 오픈소스에 무료 코드 서명을 해 주는 재단. 신청은 거절되었고 다시 신청할 계획이 없어 배포본은 서명되지 않습니다. | [23. 보안](23-Security) |
| 임시(ad-hoc) 서명 | macOS 앱에 있는 개발자 인증서 없는 서명. Gatekeeper가 막으므로 우클릭 → 열기로 허용합니다. | [1. 설치와 첫 실행](01-Install-and-First-Run) |
| `sign-windows.ps1` | 내 PC에서 자체 서명 인증서로 `.exe`에 서명하는 스크립트. 변조 여부를 알 수 있게 할 뿐 보안 제품의 신뢰를 얻지는 못합니다. | [1. 설치와 첫 실행](01-Install-and-First-Run) |
| MIT | Karsenia 소스 코드의 라이선스(0.1.5 빌드만 GPL-3.0-only). | [23. 보안](23-Security) |

## 다음으로

- 처음이라면 [1. 설치와 첫 실행](01-Install-and-First-Run)부터 읽으세요.
- 화면의 키와 명령: [20. 단축키와 명령](20-Shortcuts-and-Commands)
- 자주 막히는 곳: [24. 문제 해결](24-Troubleshooting), [25. 자주 묻는 질문](25-FAQ)
- 보안 모델: [23. 보안](23-Security)
