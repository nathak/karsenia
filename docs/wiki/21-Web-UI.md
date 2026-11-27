# 21. 웹 화면 (`tenrec` 프로그램)

## 한눈에

- Karsenia에는 화면이 두 가지 있습니다. 하나는 이 위키의 대부분이 설명하는 **데스크톱 앱**(`karsenia-desktop`, Slint), 다른 하나는 **웹 화면**입니다. 웹 화면은 `tenrec`이라는 프로그램이 이 컴퓨터에서만 여는 작은 웹 서버이고, 브라우저로 접속합니다. 릴리스 zip에는 데스크톱 앱만 들어 있으며, 웹 화면은 소스에서 `cargo run`으로 실행합니다(README의 빌드 절).
- 시작하면 터미널에 `Karsenia is running. Open:` 아래에 `http://127.0.0.1:포트/#t=토큰` 주소가 나옵니다. **그 주소를 그대로** 브라우저에서 엽니다. 토큰이 없으면 연결되지 않습니다.
- 웹 화면은 데스크톱 앱보다 **기능이 적습니다**: 보드, 팀, VHDB 페이지, 사용량·비용 화면, 명령 팔레트, "/" 메뉴, 알림, 트레이, CLI 세션 가져오기, 프로젝트 확인 카드가 없습니다(아래 비교표).
- 보안은 로컬 전용입니다: `127.0.0.1`에만 열리고, `Host`와 `Origin`을 검사하고, 토큰이 필요합니다. [23. 보안](23-Security)도 보세요.
- 뒷부분은 개발자용으로 WebSocket 메시지(op) 목록을 표로 정리했습니다.

## 1. 시작하는 방법

### 명령

```sh
cargo run                                       # 빈 포트를 골라 시작
cargo run -- --port 4311 --data ./data --claude /path/to/claude
cargo run -- --terminal                         # 터미널 기능도 켬(Linux/macOS)
cargo run -- --live                             # 읽기 전용 라이브 보기도 함께 시작
```

`cargo run`은 기본 바이너리 `tenrec`을 실행합니다. 이미 만들어 둔 `tenrec` 프로그램이 있으면 `tenrec --port 4311`처럼 직접 실행해도 됩니다.

### 플래그와 환경 변수

| 플래그 | 환경 변수 | 설명 | 기본값 |
|---|---|---|---|
| `--port N` | - | 웹 서버 포트. `0`이면 비어 있는 포트를 골라 씁니다. 숫자가 아니면 시작하지 않고 "--port needs a number"를 출력하고 종료 코드 2로 끝납니다. | 0(자동) |
| `--data <폴더>` | `TENREC_DATA` | 데이터 폴더 | `~/.local/share/tenrec` (Windows: `%USERPROFILE%\.local\share\tenrec`). 예전 이름 `smart-workbench-app` 폴더가 이미 있고 새 폴더가 없으면 그것을 씁니다. `SWB_APP_DATA`도 인식합니다. |
| `--claude <경로>` | `TENREC_CLAUDE` | `claude` 프로그램 경로 | `PATH`의 `claude` |
| `--terminal` | `TENREC_TERMINAL=1` | 터미널 탭 켜기 | 꺼짐 |
| `--live` | - | 라이브 보기를 기본 포트(4317, 쓰고 있으면 다음 빈 포트)로 함께 시작 | 꺼짐 |
| `--live-port N` | - | 라이브 보기의 포트 지정 | - |
| `--live-short` | - | 라이브 보기에서 프롬프트를 120자로 줄여 보냄(서브 에이전트 지시·답은 보내지 않음) | 꺼짐 |
| `-h`, `--help` | - | 사용법을 출력하고 종료 코드 2로 끝남 | - |
| (알 수 없는 옵션) | - | "unknown option …"을 출력하고 종료 코드 2 | - |
| - | `TENREC_UI_DIR=./ui` | 웹 화면 파일을 디스크에서 읽습니다(개발용, 다시 빌드 필요 없음). | 내장 파일 |

- 시작 시 출력(영문 고정): `Karsenia is running. Open:` + 주소. `--live`를 줬다면 `Live view (read only; it shows prompts and commands, secrets masked):` + 라이브 보기 주소가 이어서 나옵니다. 라이브 보기가 못 열리면 `the live view could not start: …`가 나오지만 웹 화면은 계속 동작합니다.
- 끝내기: 터미널에서 `Ctrl+C`(Windows는 콘솔을 닫는 것도 포함) 또는 `SIGTERM`. 이때 앱이 `claude` 프로세스 그룹과 터미널 세션을 모두 끝내고 종료합니다.
- 서버 시작 실패(예: 포트 사용 중)는 `could not start: …`를 출력하고 종료 코드 1로 끝납니다.
- **Windows**: `--terminal`을 주면 "the terminal is not available on Windows"로 종료합니다. 데이터 폴더가 사용자 프로필(`%USERPROFILE%`) 안에 있어야 하며 아니면 시작하지 않습니다. `claude`는 `.exe`만 실행됩니다.
- 서브 명령: `tenrec mcp`, `tenrec guard …`, `tenrec stop-gate …`는 사람이 쓰는 것이 아니라 `claude`가 채팅마다 부르는 내부용(MCP 서버, 가드 훅, 정지 게이트)입니다. 데스크톱 앱 파일도 같은 서브 명령을 갖습니다.

### 주소의 모양과 토큰

```
http://127.0.0.1:4311/#t=<무작위 토큰>
```

- 토큰은 `#` 뒤(주소 조각)에 있어서 **HTTP로 서버에 보내지지 않습니다**. 페이지가 열리면 토큰을 그 탭의 `sessionStorage`로 옮기고 주소 표시줄을 `/`로 지웁니다. 탭을 닫으면 토큰이 사라지고, 같은 탭을 새로고침하는 것은 됩니다. 토큰은 서버를 시작할 때마다 새로 만들어지므로, 서버를 다시 시작하면 새로 출력된 주소로 다시 열어야 합니다.
- 브라우저는 주소를 이력이나 자동 완성에 남길 수 있습니다(페이지가 지우기 전). 이 주소는 **터미널과 같은 권한**을 줍니다. 다른 사람에게 보내거나 화면 공유에 보이지 마세요.
- `localhost`로도 열리지만 `Host`가 `127.0.0.1:포트` 또는 `localhost:포트`여야 하므로 IP 주소(`127.0.0.1`)로 여는 것이 가장 안전합니다. 같은 컴퓨터의 다른 이름이나 다른 컴퓨터에서는 열 수 없습니다.

## 2. 데스크톱 앱과 무엇이 다른가

| 기능 | 데스크톱 앱 | 웹 화면 |
|---|---|---|
| 채팅(스트리밍, 도구 카드, 서브 에이전트, 이미지 첨부, 중단) | 있음 | 있음 |
| 페이지(사이드바 탭) | 대화, 메모리, 스킬, 예약, 파일, 팀, VHDB, 보드 + 설정, 새 대화·계정 관리 | **대화, 메모리, 스킬, 예약, 파일**(5개) |
| 보드 | 있음(`Alt+8`) | 없음(NOTES.md: "a web board"는 안 한 일). 서버에는 `board` 메시지가 있어 같은 줄 데이터를 줍니다. |
| 팀(워크벤치) 페이지, VHDB 페이지 | 있음 | 없음. 머리글에 "team plug-in", "vhdb" 칩만 표시 |
| 설정 화면(언어, 예산, 글자 크기, 자동 저장 스위치) | 있음([19. 설정](19-Settings)) | **없음.** 언어는 브라우저 언어, 테마는 머리글 단추 |
| 언어 | 설정에서 고름(한국어/English) | 브라우저 언어가 `en`으로 시작하면 영어, 그 외는 한국어. 바꾸는 화면 없음 |
| 테마 | 다크/라이트/시스템 | 머리글의 단추 하나로 순환: 다크 → 라이트 → 시스템 → 다크. 브라우저 `localStorage`(`tenrec-theme`)에 저장 |
| 창 확대 | `Ctrl+=` 등 | 브라우저 자체 확대 |
| 명령 팔레트(`Ctrl+K`), `Alt+숫자` 이동 | 있음 | 없음 |
| 입력창의 "/" 메뉴 | 있음 | 없음(슬래시 명령을 직접 쳐서 보내는 것은 가능) |
| 사용량 한도 칩·카드, 비용 표시, 예산 | 있음 | 화면 없음. 서버는 `account_usage`, `cost_ledger` 등 메시지로 데이터를 줍니다. |
| 알림, 트레이 아이콘 | Windows 풍선 알림 / Linux `notify-send`, Windows 트레이 | **없음**(브라우저 탭이 열려 있어도 알림을 띄우지 않음) |
| 프로젝트 확인 카드(신뢰 / 설정 없이 시작 / 나중에) | 있음 | **카드가 없습니다.** 확인 결과가 있으면 첫 메시지가 거절되고 이유가 **글로**만 나옵니다. 결정은 데스크톱 앱에서 해야 합니다(NOTES.md). |
| 기억된 신뢰, 프로젝트별 폼 기본값, 최근 프로젝트 | 있음 | 새 채팅 폼이 같은 메시지(`project_defaults`, `recent_projects`, `project_trust_forget`)를 써서 채워 줍니다. 단, 신뢰를 **기억시키는** 카드가 웹에는 없으므로 기억은 데스크톱 앱에서만 생깁니다. |
| 폴더 선택 창("찾아보기") | 있음 | 없음(경로를 직접 입력) |
| 계정 관리 | 별도 페이지 | 사이드바의 접이식 **계정** 상자와 머리글 선택 상자. 웹에서만 **Plugins**(다른 계정에 플러그인 설치) 기능이 있음 |
| 모델 제공자 | 설정 카드 | 사이드바의 접이식 **모델 제공자** 상자(컨테이너 설정 포함). 웹은 제공자 탭도 가짐 |
| 계정 전환("계정 전환" 카드) | 있음 | 없음 |
| CLI 세션 불러오기 | 있음 | 없음 |
| 텍스트로 보기 | 있음 | 없음 |
| 터미널 | Linux/macOS에서 `TENREC_TERMINAL=1`일 때 파일 페이지의 서랍 | `--terminal`일 때 머리글의 `>_` 단추(실제 PTY, 한 줄 입력, 컬러·전체화면 프로그램 미지원). Windows는 없음 |
| 파일 편집기 | 최대 256KB 텍스트(Windows는 목록만 보임) | 최대 1MiB 텍스트, 이름 바꾸기·삭제·휴지통·복원 등 전체 기능 |
| 파일 보기(Markdown 렌더, 구문 색) | 있음 | 없음(텍스트 편집기만) |
| 디버그 | **디버그** 화면(claude 시작 방식, API 로그 스위치 등) | 머리글 `⋯` 단추로 여는 원시 이벤트 서랍 |
| 라이브 보기 | 팀 페이지 카드에서 시작 | `--live`/`--live-port`로 시작 |
| worktree 채팅 | 있음 | 있음(채팅 위의 띠에 **병합 점검**, **정리**) |
| 항상 켜진 내장 워크벤치 | 항상 켜짐 | `settings.json`의 `workbench_native`가 켜졌을 때만, 아니면 SmartWorkbench 플러그인 |
| 한 데이터 폴더에 하나만 실행 | 앱이 막음("이미 실행 중입니다") | 웹 서버의 이런 잠금은 코드로 확인하지 못함 |

> 같은 데이터 폴더를 데스크톱 앱과 웹 서버가 동시에 쓰는 것은 권하지 않습니다. 컨테이너 정리 등 앱의 시작 처리가 서로의 것을 건드릴 수 있습니다(NOTES.md: "Only one app should use a data folder at a time").

## 3. 화면 구성

### 사이드바

위에서 아래로:

1. **브랜드 상자**: `Karsenia`, `claude code · local`, 테마 단추, 연결 상태 알약(연결됨 등).
2. **탭 5개**: 대화(Chats), 메모리(Memory), 스킬(Skills), 예약(Schedule), 파일(Files). 메모리·스킬·예약에는 대기 중인 항목 수 배지가 붙을 수 있습니다.
3. **계정 막대**(Accounts가 둘 이상일 때만): "계정" 선택 상자와 누구의 것인지 표시. 다른 계정에서 채팅이 승인을 기다리면 `⚠ n`, 일하고 있으면 `●` 표시가 붙습니다. 이 선택 상자는 메모리·스킬·검색과 새 채팅에 쓸 계정을 정합니다.
4. **대화 탭 영역**
   - 검색창(자리표시 "검색"): 모든 채팅에서 부분 문자열 검색, 한국어 두 글자도 됩니다. 결과를 누르면 그 채팅의 그 메시지로 이동합니다.
   - **대화 목록** 머리글: **보관함**(Archive, 보관한 채팅 보기 토글), **＋**(새 대화 폼 열기).
   - 채팅 목록(프로젝트 폴더 이름, 시간, 제목·모델, 제공자 호스트 태그).
   - 접이식 **계정**(Accounts) 상자: 목록, **새 계정**, 종류(Claude/Codex)와 이름 폼. 로그인은 직접 터미널에서 합니다([5. 계정](05-Accounts)).
   - 접이식 **모델 제공자**(Model providers) 상자: 목록, 새 제공자 폼(이름, 주소, 키 방식, 키, 기본 모델, opus/sonnet/haiku 대체 이름, 요청 헤더), 접이식 **컨테이너** 설정(런타임 경로, 이미지)([6. 제공자와 게이트웨이](06-Providers-and-Gateways)).
5. **메모리**, **스킬**, **예약**, **파일** 탭을 누르면 해당 패널이 같은 자리에 나옵니다. 내용과 칸은 각 페이지 문서([9](09-Memory), [10](10-Skills), [12](12-Schedule), [13](13-Files))와 같습니다. 메모리 패널에는 **자동 저장** 선택(끔 / 이 프로젝트 메모만 / 프로젝트 + 나에 대한 메모), 스킬 패널에는 자동 제안 체크박스, 예약 패널에는 예약 실행 체크박스가 있습니다. 이 스위치들이 웹에서의 "설정"입니다.
6. **하단**: 현재 모델과 제공자 표시, **계정**/**모델 제공자** 바로가기 단추.

### 새 대화 폼 (사이드바의 **＋**)

| 칸 | 설명 |
|---|---|
| 폴더 | 프로젝트 폴더의 경로를 입력. 자리표시 `/home/you/project`. 칸 아래에 **최근 프로젝트**(최근 만든 여덟 곳)가 나오며 누르면 채워집니다. |
| 대화 이름(선택) | 최대 60자. 이름을 주면 첫 메시지가 제목을 덮어쓰지 않습니다. |
| 모델 | 기본(default), haiku, sonnet, opus |
| 제공자 | 기본은 "내 Claude 로그인". 제공자를 고르면 안내가 나옵니다. |
| 계정 | 계정이 여럿일 때만 나옴 |
| worktree 사용 체크박스 | "격리된 worktree에서 시작" 계열 문구. 새 브랜치 `tenrec/<id>`에서 일하게 합니다([18. worktree](18-Worktrees)). |
| 컨테이너 사용 체크박스 | 컨테이너 설정이 준비되었고 제공자를 고른 경우에만 나옴 |
| 권한 모드 | 선택 상자 + 설명. `bypassPermissions`(모든 확인 건너뜀)는 확인을 한 번 더 거칩니다. |
| 기억된 신뢰 / 기본값 안내 | 해당 폴더에 기억된 신뢰나 채워 준 기본값이 있으면 문구와 **신뢰 잊기**, **기본값으로** 버튼이 나옵니다. |
| **만들기** / **취소** | 만들기 / 닫기 |

폼 칸의 의미와 경고는 [2. 새 대화](02-New-Chat)에 자세히 있습니다.

### 채팅 머리글과 입력창

- 머리글: 작업 경로(PWD), 제목, 팀·VHDB 칩, 계정 알약, 권한 모드 알약(`bypassPermissions`는 붉은색), 모델 선택(턴 사이에만 바뀜), **이름 변경**, **보관**/**보관 해제**, **삭제**, 상태 알약(대기/작업 중/종료됨), 마지막 턴의 비용·토큰 알약, 터미널(`>_`, `--terminal`일 때만), 디버그(`⋯`).
- worktree 채팅은 머리글 아래에 띠가 보이고 **병합 점검**, **정리** 단추와 점검 결과 패널이 있습니다.
- 제공자 채팅은 "이 제공자가 대화 전체를 봅니다" 취지의 배너가 붙습니다.
- 입력창: 여러 줄 글상자, **이미지** 첨부(png, jpeg, gif, webp, 장당 5MB, 메시지당 5장), 모델 칩, 힌트 "Enter 전송 · Shift+Enter 줄바꿈", **중단**(작업 중에만), **보내기**.
- 권한 요청은 대화 상자(`<dialog>`)로 뜹니다: 도구 이름, 설명, 입력(JSON), 막힌 경로, Claude가 제안한 규칙(참고용), **거절 사유** 칸, **거절**, **이번만 허용**, 그리고 요청에 기억할 규칙이 실려 오면 "이번 실행 동안 허용"/"이 프로젝트에서 항상 허용" 단추. `mcp__tenrec__search_history` 도구에만 "이 대화에서 허용"이 나옵니다. 창을 닫아도 요청은 대기로 남고 자동으로 허용되지 않습니다. 자세한 설명은 [4. 권한과 프로젝트 확인](04-Permissions-and-Project-Check)을 보세요.
- 키: [20. 단축키와 명령](20-Shortcuts-and-Commands)의 "웹 화면의 키"를 보세요.

## 4. 보안 규칙

서버(`src/server/auth.rs`, `mod.rs`)가 지키는 것:

| 규칙 | 설명 |
|---|---|
| **127.0.0.1에만 바인드** | 다른 컴퓨터에서 접속할 수 없습니다. 포트는 `--port`(0이면 자동). |
| **`Host` 검사** | 모든 요청의 `Host`가 `127.0.0.1:포트` 또는 `localhost:포트`여야 합니다. 아니면 421("wrong host"). 다른 이름이 127.0.0.1로 가리키는 DNS 재바인딩 공격을 막습니다. |
| **`Origin` 검사** | WebSocket은 `Origin`이 정확히 `http://127.0.0.1:포트` 또는 `http://localhost:포트`일 때만 열립니다. `Origin`이 없으면 거부합니다. |
| **토큰** | WebSocket은 연결 후 **5초 안에** 첫 메시지로 `{"op":"auth","token":"…"}`를 보내야 하고, 틀리거나 늦으면 닫힙니다(일정 시간 비교). 이미지 가져오기 `GET /api/file`은 `Authorization: Bearer <토큰>` 헤더가 필요합니다(없으면 401). |
| **CSP 등 응답 헤더** | `default-src 'self'`로 시작하는 엄격한 CSP(인라인 스크립트 없음, 외부 이미지·스크립트 없음), `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, `Cache-Control: no-store` |
| **마크다운 정화** | 채팅 글은 DOMPurify로 정화하며 이미지와 폼 태그는 제거합니다. 링크는 새 탭(`noopener noreferrer`)으로 엽니다. |
| **메시지 크기** | 한 WebSocket 메시지는 최대 40MB(5MB 이미지 5장의 base64 정도) |
| **이미지 엔드포인트** | `GET /api/file?sid=…&path=…`는 프로젝트 안의 이미지 파일(SVG 제외)만, 편집기와 같은 프로젝트 확인(데이터 폴더·홈 폴더·자격 증명 위치 불가)을 통과할 때만 줍니다. |

기억할 점:

- **토큰이 곧 열쇠**입니다. 같은 컴퓨터의 다른 사용자도 127.0.0.1에 접속할 수는 있으므로(같은 호스트의 로컬 포트), 토큰이 그 사용자들을 막는 유일한 장벽입니다.
- 서버는 `Origin`을 속이는 같은 컴퓨터의 프로그램이 소켓을 열고 **토큰 확인 전에** 최대 40MB를 버퍼에 쌓게 할 수 있습니다(NOTES.md의 알려진 한계).
- 웹 화면에서 터미널(`--terminal`)을 켜면 **토큰을 가진 누구나 셸을 쓸 수 있습니다**. 그래서 터미널은 설정이 아니라 시작 옵션입니다. 토큰이 새는 사고만으로 셸이 열리지 않게 하기 위해서입니다.
- 이 서버는 샌드박스가 아닙니다. 주소를 터미널처럼 다루세요.

## 5. 개발자용: WebSocket 프로토콜 개요

> 이 절은 화면을 만들거나 스크립트로 연결하려는 개발자를 위한 개요입니다. 내부 프로토콜이므로 버전이 바뀌면 달라질 수 있습니다(메시지에 `"v": 1`이 있음).

### 연결과 모양

1. `ws://127.0.0.1:포트/ws`에 연결합니다. 요청의 `Host`와 `Origin`이 위 규칙을 지켜야 합니다.
2. **5초 안에** 텍스트 메시지 `{"op":"auth","token":"<토큰>"}`를 보냅니다.
3. 서버가 먼저 `hello`를 보냅니다(`sessions` 목록, `terminal` 켜짐 여부). 그 뒤로 이 연결로 일어나는 모든 일과 앱 전체 이벤트(`memory_changed`, `skills_changed`, `sched_changed`, `cost_changed`, `usage_changed` 등)가 흘러옵니다.
4. 클라이언트→서버: JSON 텍스트 `{"op": "<이름>", …인수}`. 응답이 필요한 것은 클라이언트가 `req`/`rid`를 실어 보내면 응답이 그 값을 돌려줍니다.
5. 서버→클라이언트: JSON 텍스트 `{"v":1,"kind":"<종류>","sid":"<채팅 id 또는 null>","data":{…}}`. 채팅의 이벤트는 여기에 `seq`(일련번호)와 `ts`(ms)가 더 붙습니다.
6. 터미널 출력만 **바이너리 프레임**입니다: `[1][터미널 id][바이트 ≤16KiB]`(출력), `[2][터미널 id][종료 코드]`(종료).
7. 알 수 없는 `op`는 `error` 메시지("unknown op")로 돌려줍니다. JSON이 아닌 글은 "not JSON"입니다.
8. 페이지를 닫아도 채팅과 대기 중인 권한 요청은 멈추거나 자동 응답되지 않습니다. 다시 연결해 `attach`(`after_seq`)로 놓친 이벤트를 받습니다.
9. 계정에 속한 메모·스킬·검색 요청에는 `"account": "<id>"` 또는 `"account": null`(기본 계정)이 **반드시** 있어야 하며, 없으면 거부됩니다.

### 채팅(코어) op

| op | 하는 일 | 주요 인수 / 응답 `kind` |
|---|---|---|
| `auth` | 연결 인증(첫 메시지) | `token` |
| `list` | 채팅 목록을 다시 받기 | → `hello` |
| `new` | 새 채팅 만들기 | `cwd`, `model`, `provider`, `container`, `worktree`, `account`, `permission`(+`confirm_bypass`), `name` → `created`(+`attached`) |
| `attach` | 채팅을 따라가기(놓친 이벤트 재전송) | `sid`, `after_seq` → 이벤트들, `attached` |
| `send` | 메시지 보내기 | `sid`, `text`, `images`(`media_type`, `data` base64) |
| `interrupt` | 진행 중인 턴 중단 | `sid` |
| `stop` | 채팅의 `claude` 프로세스 끝내기 | `sid` |
| `permission` | 권한 요청에 답하기 | `sid`, `request_id`, `allow`, `message`, `remember`, `grant`(`session`/`always`) |
| `set_model` | 모델 바꾸기(턴 사이) | `sid`, `model`(빈 값/`default`는 기본) |
| `rename` | 제목 바꾸기 | `sid`, `title` → `renamed` |
| `archive` / `unarchive` | 목록에서 치우기/되돌리기 | `sid` → `archived` |
| `delete` | 채팅 삭제 | `sid` → `deleted` |
| `search` | 모든 채팅 검색 | `q`, `req`, `cwd`, `sid`, `since`, `limit`, `account` → `search_results` |
| `board` | **보드**의 줄 데이터(읽기 전용) | `force` → `board`(`rows`) |
| `recent_projects` | 새 폼용 최근 프로젝트 | → `recent_projects`(`folders`) |
| `project_defaults` | 폴더의 기억된 폼 기본값 | `cwd`, `account` → `project_defaults` |
| `project_trust_forget` | 기억된 신뢰 잊기 | `cwd`, `account` → `project_trust_forgot` |

#### 보드 메시지

- 요청 `{"op":"board","force":false}` → 응답 `{"v":1,"kind":"board","sid":null,"data":{"rows":[…]}}`. 줄마다 채팅 한 개의 상태, 진행, 변경량, 병합 상태, 비용, 이상 신호가 들어 있습니다(필드 이름은 `src/board.rs`).
- 읽기 전용입니다. 승인·병합·삭제를 하지 않습니다. `force`가 true면 모든 worktree를 다시 점검합니다(한 채팅당 몇 초 이상 간격).
- 데스크톱 앱은 보드가 화면에 있을 때만 1.5초 간격(최소 1초)으로 묻습니다. 웹 화면에는 이 페이지가 없습니다.

### 영역별 op (접두사로 나뉨)

| 접두사 | op | 하는 일 |
|---|---|---|
| `memory_` | `memory_list`, `memory_add`, `memory_edit`, `memory_delete`, `memory_reject`, `memory_undo`, `memory_approve`, `memory_pin`, `memory_export`, `memory_setting` | 메모 보기·추가·고치기·삭제·거절(같은 처리)·되살리기·승인·고정·내보내기, 자동 저장 설정(`auto`, `card_seen`; 계정 없이 전체 공통). 응답 `memory`, `memory_result`, `memory_export` |
| `skill_` | `skill_list`, `skill_propose`, `skill_approve`, `skill_reject`, `skill_enable`, `skill_delete`, `skill_undo`, `skill_versions`, `skill_rollback`, `skill_setting` | 스킬 제안·승인·거절·켜기/끄기·삭제·되살리기·버전 기록·되돌리기, 자동 제안 스위치. 응답 `skills`, `skill_result`, `skill_versions` |
| `sched_` | `sched_list`, `sched_save`, `sched_enable`, `sched_delete`, `sched_run_now`, `sched_stop`, `sched_switch`, `sched_run`, `sched_seen` | 예약 작업 목록·저장·켜기/끄기·삭제·지금 실행·중단·전체 스위치·실행 결과 보기·읽음 표시. 응답 `sched`, `sched_result`, `sched_run_detail` |
| `provider_` | `provider_list`, `provider_save`, `provider_container`, `provider_delete` | 모델 제공자 관리, 컨테이너 런타임·이미지 저장. 응답 `providers`, `provider_result` |
| `account_` | `account_list`, `account_add`, `account_rename`, `account_delete`, `account_status`, `account_plugins`, `account_plugin_install`, `account_usage`, `account_usage_refresh` | 계정 관리, 로그인 상태 확인, 플러그인 목록·설치(웹 전용 화면), 사용량 한도 읽기·새로 읽기. 응답 `accounts`, `account_result`, `account_status`, `account_plugins`, `account_usage`, `usage_refresh` |
| `cost_` | `cost_ledger`, `cost_budget_set` | 날짜별 비용 장부와 예산 읽기, 예산 저장(0 초과 100000 이하). 응답 `cost_ledger`, `cost_result` |
| `fs_` | `fs_list`, `fs_read`, `fs_check`, `fs_write`, `fs_create`, `fs_delete`, `fs_rename`, `fs_restore`, `fs_purge`, `fs_empty_trash` | 프로젝트 파일 트리·편집기. 폴더는 항상 호스트가 채팅에서 정하고 페이지가 보낸 것이 아닙니다. 응답 `fs_listing`, `fs_text`, `fs_checked`, `fs_saved`, `fs_conflict`, `fs_created`, `fs_deleted`, `fs_renamed`, `fs_restored`, `fs_purge_summary`, `fs_purged`, `fs_needs_confirm`, `fs_error` |
| `wt_` | `wt_status`, `wt_trust`, `wt_merge`, `wt_remove` | worktree 점검, 바뀐 git 설정 수락, 병합, 정리. 응답 `wt_status`, `wt_trusted`, `wt_merged`, `wt_removed`, `wt_error` |
| `term_` | `term_open`, `term_input`, `term_resize`, `term_close` | 터미널(`--terminal`일 때만, 아니면 `term_error`). 응답 `term_opened`, `term_error` + 바이너리 프레임 |

- `fs_`, `wt_`, `term_`의 op는 `req` 값을 돌려주므로 비동기 응답을 짝지을 수 있습니다.
- `fs_delete`/`fs_create`/`fs_write` 등은 확인이 필요한 곳(`.claude/`, `.git` 가까이, 비밀 파일 등)에서 `fs_needs_confirm`을 먼저 돌려주고, 같은 요청에 `confirm: true`를 실어 다시 보내야 실행됩니다.
- 데스크톱 앱은 같은 op를 소켓·토큰·터미널 없이 **프로세스 안의 링크**(`server::local`)로 보냅니다. 즉 데스크톱 화면과 웹 화면은 같은 코드가 답합니다.

### 서버→클라이언트 메시지 중 앱 전체 이벤트

| `kind` | 의미 |
|---|---|
| `hello` | 연결 직후와 `list` 응답: 채팅 목록과 터미널 가능 여부 |
| `created`, `deleted`, `attached`, `renamed`, `archived` | 채팅 수명 이벤트 |
| `error` | 요청 실패(`data.message`) |
| `memory_changed`, `memory_notice`, `memory_auto` | 메모가 바뀌었거나 자동 저장이 일어남(해당 계정을 보고 있는 화면만 다시 그림) |
| `skills_changed`, `skill_proposed`, `skill_notice` | 스킬 제안·변경 |
| `sched_changed` | 예약 작업/실행 변경(끝난 실행의 토스트와 안 읽음 개수) |
| `cost_changed`, `usage_changed` | 비용 장부, 사용량 한도 변경 |

(이 표는 코드에서 확인한 종류의 일부입니다. 채팅의 이벤트 종류(`user`, `claude`, `permission`, `permission_resolved`, `state`, `model`, `memory_used`, `skills_given`, `stderr`, `error` 등)는 화면 쪽 코드(`ui/app.js`)에서 확인했고 전체 목록은 확인하지 못했습니다. 모르는 이벤트는 원시 JSON으로 디버그 서랍에 보이므로 새 CLI 버전이 화면을 깨지 않습니다.)

## 6. 라이브 보기 (읽기 전용 웹 화면)

- 웹 서버와 **별개의** 서버입니다. `--live`(또는 `--live-port N`)로 시작하면 `127.0.0.1`의 4317(쓰는 중이면 다음 빈 포트, 20번까지 시도)에서 열립니다. 데스크톱 앱에서는 팀 페이지 카드에서 시작합니다.
- 주소: `http://127.0.0.1:포트/#t=토큰`. 토큰은 웹 서버와 **다른** 토큰이며 매번 새로 만들어집니다. `/api` 호출은 `Authorization` 헤더의 토큰이 필요하고 주소의 토큰은 무시됩니다.
- GET만 받습니다(다른 메서드는 405). 페이지 파일과 `/api` 세 가지 외의 경로는 404입니다. 파일, 데이터 폴더, 메시지 보내기·질문에 답하기는 경로 자체가 없습니다.
- 채팅마다 탭으로 프롬프트, 도구 호출(위험·가드 표시, 걸린 시간, 결과), 서브 에이전트, 대기 중인 질문, 컨텍스트 게이지, 토큰·비용을 보여 줍니다. 글은 서버에서 **비밀값을 가린 뒤**(키·토큰 형식, URL의 자격 증명, 개인 키, 이름이 붙은 비밀값) 2000자로 잘라 보냅니다. 비밀 파일에 대한 호출은 입력·결과를 아예 보내지 않습니다. 가리기는 패턴 목록이라 이름이나 알려진 형식이 없는 맨 토큰은 새어 나갈 수 있습니다.
- 자세한 설명은 [15. 라이브 보기](15-Live-View)에 있습니다.

## 자주 하는 실수

- **주소를 열었는데 "연결 안 됨"입니다.** 터미널에 출력된 **전체 주소(`#t=…` 포함)**를 쓰세요. 서버를 다시 시작했다면 새 주소가 필요합니다. 북마크해 둔 옛 주소는 토큰이 달라 쓸 수 없습니다.
- **다른 컴퓨터나 휴대폰에서 열려고 합니다.** 열리지 않도록 만든 것입니다. 127.0.0.1 전용입니다. 포트를 외부에 중계(터널 등)하는 것은 안전을 보장하지 않으니 권하지 않습니다.
- **웹 화면에서 프로젝트 확인 카드가 안 나옵니다.** 웹에는 카드가 없습니다. 첫 메시지를 보내면 이유가 글로 나오고 거절됩니다. 데스크톱 앱에서 해당 프로젝트를 열어 결정하세요.
- **설정 화면이 없습니다.** 언어는 브라우저 언어, 테마는 머리글 단추, 자동 저장 등은 각 탭의 스위치입니다.
- **데스크톱 앱과 웹 서버를 같은 데이터 폴더로 동시에 켰습니다.** 권하지 않습니다. 둘 중 하나만 쓰거나 `--data`로 폴더를 나누세요.

## 다음으로

- 데스크톱 앱 화면 안내: [3. 채팅 화면](03-Chat-Screen)
- 키보드: [20. 단축키와 명령](20-Shortcuts-and-Commands)
- 저장되는 데이터: [22. 데이터와 개인정보](22-Data-and-Privacy)
- 보안 모델: [23. 보안](23-Security)
- 문제 해결: [24. 문제 해결](24-Troubleshooting)
