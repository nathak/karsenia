# 설치와 첫 실행

> **한눈에**
> - Karsenia는 Claude Code(`claude`)를 대신하는 프로그램이 아니라, `claude`를 **대신 실행해 주는 채팅 창**입니다. `claude`가 설치되어 있고 로그인되어 있어야 합니다.
> - 설치 프로그램은 없습니다. 압축을 풀어 실행하면 되고(Windows, macOS), Linux는 소스에서 빌드합니다.
> - 내려받은 zip은 `.sha256` 파일로 확인한 뒤 풉니다. Windows `.exe`와 macOS 앱은 **발행자 서명이 없어** 경고가 뜰 수 있습니다.
> - 모든 데이터는 **데이터 폴더**(기본 `~/.local/share/tenrec`)에 있습니다. 같은 데이터 폴더로는 앱이 **하나만** 실행됩니다.
> - 처음에는 **+ 새 대화 시작** → 프로젝트 폴더 선택 → **▶ 대화 시작** → 메시지 전송, 이 순서면 됩니다.

이 문서는 v0.1.10과 그 뒤 `main`의 변경 기준입니다. 화면의 한국어 이름은 굵게 쓰고, 처음 나올 때 영어 화면의 이름을 괄호로 덧붙입니다.

## 1. Karsenia는 무엇이고 무엇이 아닌가

**무엇인가**

- Claude Code의 터미널 화면 대신 쓰는 **데스크톱 채팅 창**입니다. 내부에서는 `claude`를 헤드리스(화면 없이) 방식으로 실행하고(`--input-format stream-json --output-format stream-json`), 오가는 JSON 이벤트를 채팅 화면으로 그려 줍니다.
- 터미널에서는 한눈에 보이지 않는 것을 더합니다: 사용자의 클릭을 기다리는 권한 카드, 여러 계정, 사용량과 비용, 메모와 스킬, git worktree 채팅, 모든 채팅을 한 줄씩 보여 주는 보드.
- 채팅마다 `claude` 프로세스가 하나씩 돕니다.

**무엇이 아닌가**

- `claude`의 대체품이 아닙니다. 모델 호출, 로그인, 도구 실행은 전부 `claude`가 합니다.
- **샌드박스가 아닙니다.** Claude Code가 명령을 실행할 수 있으므로 터미널처럼 다루고, 믿을 수 있는 프로젝트만 여세요. 자세한 내용은 [보안](23-Security)을 보세요.
- 이 앱은 자체 HTTP 클라이언트나 분석(애널리틱스), 충돌 보고, 업데이트 확인 기능이 없습니다(v0.1.1과 v0.1.4의 코드를 기준으로 한 점검 기록, `docs/signing.md`). 바깥으로 나가는 통신은 `claude`(또는 사용자가 설정한 게이트웨이·웹 예약 작업)가 합니다. 개요는 [데이터와 개인정보](22-Data-and-Privacy)를 보세요.
- 초기 단계(v0.1.x)입니다. 리눅스 테스트는 많지만 Windows는 자동 테스트 없이 손으로만 확인했고, macOS 앱은 빌드만 되고 Mac에서 실행해 본 적이 없습니다.

## 2. 준비물

### 2.1 Claude Code 설치와 로그인

1. Claude Code(`claude`)를 설치합니다(설치 방법은 Claude Code 공식 문서를 따르세요).
2. 터미널에서 `claude`를 한 번 실행해 로그인합니다.
3. 터미널에서 `claude --version`이 나오는지 확인합니다.

앱이 `claude`를 찾는 방법은 다음과 같습니다.

| 플랫폼 | 찾는 방법 |
|---|---|
| Linux | 환경변수 `PATH`에서 `claude`를 찾습니다. |
| Windows | `PATH`에서 `claude.exe`만 씁니다. `.cmd`/`.bat`(npm 바로가기 파일 등)는 실행하지 않습니다. |
| macOS | Finder에서 연 앱은 셸의 `PATH`를 받지 못하므로, 앱이 시작할 때 흔한 위치를 `PATH` 뒤에 덧붙입니다: `~/.local/bin`, `~/.claude/local`, `~/.npm-global/bin`, `~/.bun/bin`, `~/.volta/bin`, `/opt/homebrew/bin`, `/usr/local/bin`(존재하는 폴더만). |
| 모두 | `--claude <경로>` 옵션 또는 환경변수 `TENREC_CLAUDE`로 직접 지정할 수 있습니다. |

Windows에서 `--claude`나 `TENREC_CLAUDE` 값이 `.cmd`·`.bat` 같은 다른 확장자이면 시작이 중단됩니다(인자가 명령 해석기의 따옴표 규칙을 거치기 때문). 확장자 없이 이름만 쓰거나 `.exe`여야 합니다.

### 2.2 플랫폼 지원

| 플랫폼 | 파일 | 상태 |
|---|---|---|
| Windows 10/11, x86-64 | `karsenia-desktop-<버전>-windows-x86_64.zip` | 손으로 사용해 봄, 자동 테스트 없음 |
| macOS 11 이상(Apple 실리콘, Intel 유니버설) | `karsenia-desktop-<버전>-macos-universal.zip`(0.1.4부터) | **실험적.** CI가 컴파일·패키징만 했고 Mac에서 실행해 본 적 없음 |
| Linux | 릴리스 zip 없음, 소스에서 빌드(5장) | 테스트가 도는 환경 |

플랫폼마다 달라지는 기능은 다음과 같습니다.

| 기능 | Windows | macOS | Linux |
|---|---|---|---|
| 트레이 아이콘(창을 닫으면 숨기기) | 있음 | 없음 | 없음 |
| 데스크톱 알림 | 트레이 풍선 | 없음 | `notify-send`가 설치되어 있으면 |
| 터미널 기능 | 없음(꺼짐, `--terminal`은 시작을 거부) | 시도해 본 적 없음 | 시작 옵션을 줄 때만(`TENREC_TERMINAL=1`) |
| 컨테이너 채팅 | 꺼져 있음(Docker Desktop·Podman은 리눅스 VM 안에서 돌아 폴더 공유를 확인할 수 없음) | (코드로 확인하지 못함) | 실험적, 제공자 채팅에만 |
| 폴더 고르기 창(**찾아보기…**) | Windows 기본 창 | (코드로 확인하지 못함) | 데스크톱 포털 |
| 데이터 폴더 위치 제한 | 사용자 프로필 안이어야 함 | 없음 | 없음 |

## 3. 내려받기와 무결성 확인

1. GitHub의 **Releases** 페이지(`https://github.com/nathak/karsenia/releases/latest`)에서 플랫폼에 맞는 zip과 그 옆의 `.sha256` 파일을 같은 폴더에 내려받습니다.
2. 압축을 풀기 **전에** 해시를 확인합니다. `.sha256` 파일은 `sha256sum`이 만든 형식(해시 값, 공백, 파일 이름)입니다.

| 환경 | 명령 |
|---|---|
| Linux | `sha256sum -c karsenia-desktop-<버전>-<플랫폼>.zip.sha256` |
| macOS | `shasum -a 256 -c karsenia-desktop-<버전>-macos-universal.zip.sha256` |
| Windows(명령 프롬프트) | `certutil -hashfile karsenia-desktop-<버전>-windows-x86_64.zip SHA256` 를 실행하고, 출력된 값을 `.sha256` 파일의 값과 직접 비교합니다. |
| Windows(PowerShell) | `Get-FileHash -Algorithm SHA256 .\karsenia-desktop-<버전>-windows-x86_64.zip` 를 실행하고 `Hash` 값을 `.sha256` 파일의 값과 비교합니다(대소문자는 무시). |

`sha256sum -c`/`shasum -c`는 `OK`를 출력해야 합니다. 값이 다르면 압축을 풀지 말고 다시 내려받으세요.

참고: 0.1.0 릴리스는 이름을 바꾸기 전에 올려서 `tenrec-desktop-0.1.0-…`입니다. 0.1.3부터 zip은 개인 PC가 아니라 릴리스 태그에서 GitHub Actions가 만들며, 빌드 전에 리눅스 테스트를 먼저 돌립니다.

## 4. 플랫폼별 설치와 실행

### 4.1 Windows

zip에는 폴더 하나가 들어 있고 그 안에 다음 파일이 있습니다: `karsenia-desktop.exe`, `sign-windows.ps1`, `READ-ME-FIRST.txt`, `LICENSE`, `THIRD-PARTY-NOTICES.txt`, `FONTS-LICENSE.txt`.

1. zip을 풉니다. 설치 프로그램은 없고, 이 폴더가 곧 앱입니다. 놓고 싶은 곳(예: `C:\Users\<이름>\Apps\karsenia`)에 두세요.
2. `karsenia-desktop.exe`를 더블클릭합니다. 콘솔 창은 뜨지 않습니다.
3. 창이 열리면 6장의 화면 안내로 넘어갑니다.

**SmartScreen·보안 제품 경고.** `.exe`에는 발행자 서명이 **없습니다**. Windows SmartScreen이나 회사 보안 제품이 "알 수 없는 프로그램"이라고 경고하거나 실행을 막을 수 있습니다.

- 본인 PC라면 SmartScreen 창의 안내에 따라 실행을 허용할 수 있습니다(일반적인 Windows 동작이며, 창의 정확한 문구와 버튼은 코드로 확인하지 못함).
- 회사 PC라면 **보안 제품을 우회하려 하지 마세요.** 관리자에게 이 파일(또는 인증서·파일 해시)을 허용해 달라고 요청하세요.
- 서명 상태: 배포본은 서명되어 있지 않습니다. SignPath Foundation(오픈소스 무료 코드 서명) 신청은 거절되었고 다시 신청할 계획은 없습니다(`CODE_SIGNING.md`). 내려받은 zip은 `.sha256`으로 확인하세요.

**`sign-windows.ps1`: 본인 PC에서 자체 서명하기(선택).** 이 스크립트는 **그 Windows PC에서** `.exe`에 자체 서명 인증서로 서명합니다. 서명하면 파일이 변조되면 알아챌 수 있고 게시자 이름이 붙지만, **보안 제품이 신뢰하게 만들지는 못하며 SmartScreen에도 도움이 되지 않습니다.** 순서는 "zip의 `.sha256` 확인 → 압축 풀기 → 서명 → 실행"입니다.

실행: `.exe`가 있는 폴더에서 PowerShell로

```powershell
powershell -ExecutionPolicy Bypass -File .\sign-windows.ps1
```

그룹 정책이 이를 막으면 스크립트의 명령 몇 개를 PowerShell 창에 직접 붙여 넣어도 됩니다. 스크립트가 하는 일은 이렇습니다.

1. `.exe`의 경로를 확인합니다(기본값은 스크립트 옆의 `karsenia-desktop.exe`, 매개변수 `-Path`로 바꿀 수 있습니다). 인증서 제목은 기본 `CN=Tenrec`, 타임스탬프 서버는 기본 `http://timestamp.digicert.com`입니다.
2. 현재 사용자의 인증서 저장소(`Cert:\CurrentUser\My`)에서, 이전에 만든 자체 서명 코드 서명 인증서(개인 키 있음, 만료까지 30일 넘게 남음)를 찾습니다.
3. 없으면 새로 만듭니다: RSA 3072비트, SHA-256, 유효기간 3년, **개인 키는 내보낼 수 없음**(파일·저장소·zip 어디에도 나가지 않음). `New-SelfSignedCertificate`의 `-KeyExportPolicy`가 없는 오래된 Windows에서는 오류로 멈춥니다(Windows 10 또는 Server 2016 이상 필요).
4. 공개 인증서만 `Tenrec-codesign.cer`로 `.exe` 옆에 씁니다.
5. SHA-256으로 서명하고 타임스탬프를 붙입니다. 오프라인 등으로 타임스탬프가 안 되면 경고를 내고 타임스탬프 없이 서명합니다(이 서명은 인증서가 만료되면 검증되지 않습니다).
6. 결과를 출력합니다: 서명된 파일, 서명자와 지문, 만료일, 상태, 타임스탬프 여부, 서명 뒤의 파일 SHA-256, `.cer` 경로. 인증서를 아직 신뢰하지 않으면 상태가 `Valid`가 아닌 것이 정상입니다. 서명 자체가 실패(`NotSigned`, `HashMismatch` 등)하면 오류로 멈추며, 앱이 실행 중이면 먼저 끄고 다시 시도하세요.

주의 사항:

- 서명은 `.exe`를 그대로 덮습니다. 서명한 뒤 파일을 다시 빌드하거나 `strip`, 리소스 편집을 하면 서명이 깨집니다. 새 버전의 `.exe`는 다시 서명해야 합니다.
- 3년 뒤에는 새 인증서를 만들고 다시 신뢰해야 합니다. 다른 PC는 각자 인증서를 만듭니다.
- 회사 PC에서 `.cer`를 *신뢰할 수 있는 루트 인증 기관*과 *신뢰할 수 있는 게시자*에 넣는 것은 관리자의 결정입니다. Trend Micro Apex One 같은 제품은 인증서·폴더·파일 해시가 허용되기 전에는 여전히 막을 수 있습니다.

**트레이 아이콘(Windows 전용).** 창의 닫기 버튼을 누르면 앱이 끝나지 않고 창만 숨고 작업 표시줄 알림 영역(트레이)에 아이콘이 남습니다. 입력하던 글은 그대로 있습니다.

| 동작 | 결과 |
|---|---|
| 아이콘 클릭/더블클릭 | 창을 다시 보여 주고 앞으로 가져옵니다 |
| 아이콘 오른쪽 클릭 | 메뉴: **열기**(Open), **종료**(Quit) |
| 앱을 한 번 더 실행 | 새 앱이 뜨는 대신 숨은 창이 돌아옵니다 |
| **종료** | 저장하지 않은 파일 수정이 있으면 창이 돌아와 "저장하지 않은 수정이 있습니다. 버릴까요?"를 묻고, 없으면 바로 끝납니다 |
| 아이콘을 만들지 못했을 때 | 닫기 버튼이 앱을 끝냅니다(예전과 같음) |

트레이에 숨어 있어도 채팅이 일하던 중이면 계속 일합니다. 자세한 알림 동작은 [알림과 트레이](08-Notifications-and-Tray)를 보세요.

**데이터 폴더 제한.** Windows에서는 데이터 폴더가 사용자 프로필(`%USERPROFILE%`) 안에 있어야 합니다(`0700`/`0600` 같은 권한 비트를 쓰지 않고 프로필의 기본 접근 목록에 기대기 때문). 밖이면 메시지 상자로 `the data folder must be inside your user profile folder on Windows (use --data with a folder there)`를 보이고 시작하지 않습니다.

**로그.** 릴리스 빌드에는 콘솔이 없습니다. 앱이 알리는 내용과 충돌 기록은 `%USERPROFILE%\.local\share\tenrec\logs\desktop.log`에 남습니다(7장).

### 4.2 macOS (실험적)

> 이 앱은 Mac에서 실행해 본 적이 없습니다. 아래는 문서와 코드에 적힌 내용이며 실제 화면은 다를 수 있습니다.

1. zip을 풀면 `Karsenia.app`이 나옵니다. **응용 프로그램** 폴더로 옮깁니다.
2. 앱을 엽니다. Apple 개발자 서명과 공증이 없고(임시(ad-hoc) 서명만 있음) macOS가 "악성 소프트웨어 확인을 할 수 없다"고 말합니다. 본인 Mac이라면 둘 중 하나로 허용합니다.
   - `Karsenia.app`을 우클릭 → **열기** → **열기**
   - **시스템 설정 → 개인정보 보호 및 보안**에서 "그래도 열기"
3. 회사에서 관리하는 Mac이면 관리자에게 문의하세요. 보안 제품을 우회하려 하지 마세요.
4. `claude`를 찾지 못하면(예: `nvm` 아래에 설치) 터미널에서 지정하고 그 터미널에서 앱을 시작합니다.

```sh
export TENREC_CLAUDE=/전체/경로/claude
/Applications/Karsenia.app/Contents/MacOS/karsenia-desktop
```

(zip 안의 `READ-ME-FIRST.txt`에는 `open -a Karsenia`도 적혀 있습니다. `open`이 셸의 환경변수를 앱에 넘기는지는 코드로 확인하지 못했으므로, 실행 파일을 직접 실행하는 방법을 권합니다.)

macOS에는 **알림과 트레이 아이콘이 없습니다.** 앱은 창 밖으로 아무 말도 하지 않습니다. 터미널 기능은 Mac에서 시도해 본 적이 없습니다. 데이터 폴더는 리눅스와 같은 `~/.local/share/tenrec`입니다.

### 4.3 Linux

Linux는 릴리스 zip이 없고 소스에서 빌드합니다(다음 장).

## 5. 소스에서 빌드하고 실행하기 (Linux 기준)

필요한 것: Rust(stable, 릴리스는 1.98.1로 빌드), C 컴파일러(내장 SQLite가 C), 데스크톱 앱은 fontconfig와 freetype(Debian·Ubuntu: `libfontconfig1-dev libfreetype-dev`). C 컴파일러가 없고 `sudo`도 없다면 `docs/NOTES.md`의 "Building on a machine without a C compiler"에 사용자 영역의 Zig를 쓰는 방법이 있습니다.

저장소 폴더에서 다음 중 하나를 실행합니다.

| 명령 | 하는 일 |
|---|---|
| `cargo run --features desktop --bin karsenia-desktop` | **네이티브 데스크톱 앱**(Slint). Linux·macOS·Windows |
| `cargo run` | **웹 서버 변형**(기본 실행 파일 `tenrec`). 브라우저로 쓰는 같은 기능의 화면 |
| `cargo run -- --port 4311 --data ./data --claude /path/to/claude` | 웹 서버에 옵션을 줌 |
| `cargo test --features desktop` | 테스트(모델 호출 없음, 가짜 `claude`가 시나리오를 재생) |

`desktop` 기능을 켜야 데스크톱 앱이 빌드됩니다(`Cargo.toml`: `required-features = ["desktop"]`). 기능 없이 `cargo run`만 하면 웹 서버가 실행됩니다.

### 5.1 웹 서버 변형

`cargo run`은 서버를 열고 다음과 같이 출력합니다.

```
Karsenia is running. Open:
  http://127.0.0.1:PORT/#t=TOKEN
```

그 주소를 브라우저로 엽니다. `PORT`는 `--port`로 정하지 않으면 운영체제가 고르는 빈 포트(기본값 0)이고, `TOKEN`은 실행할 때마다 새로 만들어지는 비밀값입니다. 토큰은 주소의 `#` 뒤(프래그먼트)에 있어 HTTP로 전송되지 않으며, 화면이 열리면 `sessionStorage`로 옮기고 주소창에서 지웁니다. 이 주소는 터미널과 같다고 생각하고 남에게 주지 마세요. 서버는 `127.0.0.1`에만 열리고, 올바른 `Host`·`Origin`과 토큰이 필요합니다. 자세히는 [웹 화면](21-Web-UI)을 보세요.

### 5.2 옵션(플래그)

**웹 서버(`tenrec`)**

| 옵션 | 뜻 | 기본값 | 비고 |
|---|---|---|---|
| `--port N` | 포트 번호 | 0(빈 포트 자동) | 숫자가 아니면 `--port needs a number` |
| `--data 폴더` | 데이터 폴더 | `~/.local/share/tenrec` | `TENREC_DATA`보다 우선 |
| `--claude 프로그램` | `claude` 경로 | `PATH`의 `claude` | `TENREC_CLAUDE`보다 우선 |
| `--terminal` | 터미널 기능을 켬 | 꺼짐 | `TENREC_TERMINAL=1`과 같음. Windows에서는 `the terminal is not available on Windows`로 종료 |
| `--live` | 읽기 전용 라이브 보기를 기본 포트 4317로 함께 시작 | 꺼짐 | 주소를 출력 |
| `--live-port N` | 라이브 보기를 그 포트에서 시작 | 꺼짐 | [라이브 보기](15-Live-View) |
| `--live-short` | 라이브 보기에서 프롬프트를 짧게 줄임 | 꺼짐 | |
| `-h`, `--help` | 사용법 출력 | | |

알 수 없는 옵션은 `unknown option …`을 출력하고 종료 코드 2로 끝납니다. Ctrl+C(또는 SIGTERM)로 끝내면 `claude`와 그 자식 프로세스, 터미널 세션을 모두 종료합니다.

**데스크톱 앱(`karsenia-desktop`)**

| 옵션 | 뜻 | 기본값 |
|---|---|---|
| `--data 폴더` | 데이터 폴더 | `~/.local/share/tenrec` |
| `--claude 프로그램` | `claude` 경로 | `PATH`의 `claude` |
| `--size 1280x820` | 창 크기(픽셀) | 앱 기본 크기 |

그 밖의 인자는 조용히 무시됩니다. `karsenia-desktop mcp`, `guard`, `stop-gate`는 `claude`가 채팅마다 시작하는 내부 보조 명령이므로 직접 실행할 일이 없습니다.

### 5.3 환경변수

| 변수 | 뜻 | 적용 |
|---|---|---|
| `TENREC_DATA` | 데이터 폴더(예전 이름 `SWB_APP_DATA`도 읽음) | 둘 다 |
| `TENREC_CLAUDE` | `claude` 실행 파일 | 둘 다 |
| `TENREC_TERMINAL=1` | 터미널 기능을 켬 | 웹, 데스크톱(Unix만) |
| `TENREC_CODEX` | `codex` 프로그램 경로(Codex 계정 상태 확인용) | 둘 다 |
| `TENREC_UI_DIR` | 웹 화면을 디스크의 폴더(예: `./ui`)에서 불러옴(개발용) | 웹 |
| `RUST_LOG` | 로그 수준 필터(`tracing`) | 둘 다. 데스크톱의 기본은 `info` |
| `CLAUDE_CONFIG_DIR` | `claude`가 로그인을 두는 폴더. 기본 계정이 이 폴더를 따릅니다 | `claude`와 같음 |

`TENREC_LOGIN_BIN`, `TENREC_LOGIN_WAIT` 같은 변수도 코드에 보이지만 용도를 확인하지 못했습니다. 이 앱의 이름이 예전에 Tenrec이었기 때문에 변수, 데이터 폴더, 웹 서버 프로그램 이름 `tenrec`, 브랜치 `tenrec/<id>`는 그 이름을 그대로 씁니다(이미 저장된 것이 사라지지 않게).

## 6. 데이터 폴더

### 6.1 위치

| 우선순위 | 위치 |
|---|---|
| 1 | `--data <폴더>` |
| 2 | 환경변수 `TENREC_DATA`(그다음 `SWB_APP_DATA`) |
| 3 | `~/.local/share/tenrec` (Windows: `%USERPROFILE%\.local\share\tenrec`) |

예외: `~/.local/share/tenrec`가 없고 첫 이름으로 만든 `~/.local/share/smart-workbench-app` 폴더가 있으면 그것을 그대로 씁니다(옮기면 경로로 만든 해시가 바뀌기 때문).

### 6.2 옮기는 방법

1. 앱을 완전히 끕니다(Windows는 트레이 아이콘의 **종료**까지).
2. 데이터 폴더 전체를 새 위치로 복사하거나 옮깁니다.
3. 새 위치를 `--data`로 주거나 `TENREC_DATA`를 설정해 앱을 시작합니다.

Windows에서는 새 위치도 사용자 프로필 안이어야 합니다. 앱 안에는 데이터 폴더의 경로로 만든 값(예: 컨테이너 표식)을 쓰는 곳이 있다는 점이 코드에 적혀 있습니다. 그래서 옮긴 뒤 첫 실행에서 채팅이 모두 보이는지 확인하세요(옮긴 폴더에서 실제로 문제가 생기는지는 코드로 확인하지 못함). 다른 컴퓨터로 옮기는 경우 프로젝트 경로가 다르면 그 채팅은 폴더를 찾지 못합니다([FAQ](25-FAQ)).

### 6.3 안에 무엇이 있나

Linux·macOS에서는 폴더가 `0700`, 파일이 `0600`입니다. 모든 항목이 항상 있는 것은 아니며, 기능을 쓸 때 생깁니다.

| 경로 | 내용 |
|---|---|
| `<채팅id>.meta.json`, `<채팅id>.jsonl` | 채팅 하나의 설정(폴더, 모델, 계정 등)과 이벤트 기록(한 줄에 이벤트 하나). 다시 열기·이어 하기의 근거 |
| `index.sqlite` | 전문 검색 색인(캐시). 기록 파일에서 다시 만들 수 있음 |
| `memory.sqlite` | 메모(원본 데이터, 다시 만들 수 없음) |
| `skills.sqlite` | 스킬과 제안 |
| `schedule.sqlite` | 예약 작업과 실행 결과 |
| `settings.json` | 앱 스위치(메모 자동 저장 등), `worktree_root`, 컨테이너 런타임 등 |
| `desktop.json` | 데스크톱 창이 기억하는 것: 언어, 테마, 확대 비율, 마지막 폴더, 알림 켬/끔 등 |
| `providers.json` | 모델 제공자 목록과 키(`0600`) |
| `accounts.json` | 추가 계정의 이름과 id(토큰은 없음) |
| `accounts/<id>/` | 추가 계정의 `claude` 설정 폴더(그 계정의 로그인이 여기에 저장됨) |
| `stores/<id>/` | 추가 계정의 메모·스킬·색인 |
| `usage.json`, `costs.json` | 사용 한도 수치, 비용 기록 |
| `project_defaults.json`, `project_trust.json` | 프로젝트별 새 대화 폼 기본값, 기억한 프로젝트 신뢰 |
| `workbench/chat/<id>.json` | 채팅별 작업 계약(목표·제약·완료 조건 등) |
| `attachments/<id>/` | 채팅에 첨부해 앱 폴더에 저장한 파일 |
| `chatcfg/<id>/` | 제공자 채팅이 쓰는 별도 설정 폴더 |
| `sched/<번호>/` | 예약 작업이 도는 빈 폴더 |
| `run/` | 실행 중에만 쓰는 임시 파일(메모·스킬 전달 파일, `<id>.debug.log`, Windows의 `no-hooks`). 비정상 종료로 남은 것은 다음 시작 때 정리됨 |
| `logs/desktop.log` | 데스크톱 앱의 보고와 충돌 기록(1MB를 넘으면 지우고 새로 시작) |
| `desktop.lock` | "데이터 폴더당 앱 하나" 잠금 파일 |
| `mcp.sock` | `claude`가 앱에 말 거는 소켓(Windows는 이름 있는 파이프, 경로가 너무 길면 `$XDG_RUNTIME_DIR`) |

데이터 폴더 밖에도 흔적이 생깁니다.

- worktree 채팅의 작업 폴더: `<worktree_root>/<프로젝트이름>-<8자리 숫자>/<채팅id>`. `worktree_root`는 `settings.json`에서 바꾸고, 기본은 `~/tenrec-worktrees`입니다. 프로젝트 저장소에는 `tenrec/<id>` 브랜치가 생깁니다([Worktree](18-Worktrees)).
- 파일 화면에서 삭제한 항목: 프로젝트 루트의 `.tenrec-trash/`([파일](13-Files)).
- "이 프로젝트에서 항상 허용"을 고르면 Claude Code가 프로젝트의 `.claude/settings.local.json`에 규칙을 씁니다.

## 7. 처음 실행하면 보이는 것

처음 켜면 화면 언어는 **시스템 언어**를 따르고(`ko`로 시작하면 한국어, 그 밖은 영어, 알 수 없으면 한국어), 테마는 **다크**입니다. 가장 최근 채팅이 있으면 그것이 열려 있고, 처음이라 채팅이 없으면 "왼쪽에서 대화를 고르거나 + 로 새 대화를 만드세요."(Pick a chat on the left or start one with +.)라는 안내만 보입니다.

시작할 때 이름이 있는 채팅(최대 12개)의 `claude`가 미리 시작되기도 합니다. 다른 세션이 이름으로 찾을 수 있게 하기 위해서입니다.

### 7.1 언어와 테마, 글자 크기

**설정**(Settings) 화면의 **표시 언어 및 외관**(Language and look) 카드에서 바꿉니다.

| 항목 | 선택지 | 적용 시점 |
|---|---|---|
| **표시 언어**(Language) | 한국어 / English | **다시 시작하면** 적용됩니다("다시 시작하면 적용됩니다.") |
| **테마 모드**(Theme) | **다크** / **라이트** / **시스템** | 바로 적용. **시스템**은 앱을 시작할 때의 운영체제 설정을 따릅니다 |
| **글자 크기**(Text size) | `−` / `+` / 가운데 비율을 누르면 100% | 바로 적용. 80~160%, 10% 단위 |

`Ctrl+=`, `Ctrl+-`, `Ctrl+0`으로 글자 크기(창 전체 확대·축소)를 바꿀 수도 있습니다. 선택은 `desktop.json`에 저장됩니다. 설정 화면의 나머지는 [설정](19-Settings)에서 설명합니다.

### 7.2 창의 구성

창은 왼쪽 **사이드바**(폭 280px), 위쪽 **헤더**, 가운데 **본문**으로 되어 있습니다. 창 높이는 640px보다 작아지지 않습니다.

**사이드바(위에서 아래로)**

| 부분 | 설명 |
|---|---|
| 상표 | `KARSENIA`, 부제 `claude code · 데스크톱`(claude code · desktop), 초록색 **● 실행 중**(RUNNING) 배지 |
| **계정 컨텍스트**(ACCOUNT CONTEXT) | **계정 선택 상자**(드롭다운) 하나. 지금 화면이 보여 주는 계정을 고릅니다. 다른 계정에서 일하거나 기다리는 채팅이 있으면 선택 상자 옆에 `⚠ n`(기다림) 또는 `●`(작업 중) 배지가 붙습니다. 메모리·스킬·검색·사용량 칩·새 대화가 이 계정을 따릅니다. 자세히는 [계정](05-Accounts) |
| 페이지 목록 | **대화**(Chats) `⌥1` · **메모리**(Memory) `⌥2` · **스킬**(Skills) `⌥3` · **예약**(Schedule) `⌥4`(안 읽은 실행 수 배지) · **파일**(Files) `⌥5` · **스마트워크벤치**(SmartWorkbench, 팀 페이지) `⌥6` · **VHDB** `⌥7` · **보드**(Board) `⌥8` |
| **검색창** | 자리 표시 "모든 대화에서 검색"(Search every chat). 입력하면 아래 채팅 목록이 검색 결과(제목, 메타 정보, 일치한 문장)로 바뀌고, 누르면 그 채팅의 해당 메시지로 갑니다. 결과가 없으면 "결과가 없습니다". [검색](11-Search-and-Import) |
| **채팅 목록** | 머리글 `ACTIVE SESSIONS`, 오른쪽에 **보관함**(Archive) 토글(보관한 채팅 보이기), 초록 점, `+` 버튼(새 대화). 채팅은 **프로젝트 폴더별로 묶여** 있고 폴더 줄을 누르면 접고 펼칩니다. 각 채팅 카드: 제목, `⎇`(worktree 채팅), 권한 대기 수 배지, 상태 태그 `Active`(작업 중)/`Idle`(대기)/`Ended`(종료), 시각. 이 계정에 채팅이 없으면 "이 계정에는 대화가 없습니다." |
| 연결 카드 | 현재 모델 이름, `공급자: …`(예: "Claude 로그인으로 실행"), `… · 연결됨`. **창이 충분히 높을 때만** 보입니다 |
| **+ 새 대화 시작**(New chat) | 큰 파란 버튼 |
| **설정**(Settings) | 왼쪽 아래 버튼. 설정 화면은 예약 페이지와 같은 화면의 오른쪽 열입니다 |
| **CLI 세션**(CLI sessions) | 오른쪽 아래 버튼. 터미널에서 쓰던 `claude` 세션을 불러오는 화면을 엽니다 |

**헤더**: 왼쪽 **계정 관리**(Accounts) 탭(새 대화와 계정 관리 화면을 엽니다), 위치 표시(작업공간 / 프로젝트, worktree 채팅이면 `⎇ 브랜치`), 사용 한도 칩(예: `5시간 85%`), 마지막 결과의 **토큰**(TOKENS)과 **예상 비용**(EST. COST). 채팅이 열려 있으면 그 아래 줄에 제목, `DIR:` 경로, 계정·권한 모드 배지, 상태, 모델 선택, **이름 변경**, **텍스트로 보기**, **삭제** 등과 **더 보기** 메뉴가 있습니다. 채팅 화면은 [채팅 화면](03-Chat-Screen)에서 자세히 다룹니다.

**페이지 이동 키**: `Alt+1` … `Alt+8`(또는 `Ctrl+1` … `Ctrl+8`) — 1 대화, 2 메모리, 3 스킬, 4 예약, 5 파일, 6 팀, 7 VHDB, 8 보드. 설정에는 번호 키가 없습니다. `Ctrl+K`는 명령 팔레트(Command palette)입니다. 전체 목록은 [단축키와 명령](20-Shortcuts-and-Commands)에 있습니다.

## 8. 첫 대화 시작하기 (5단계)

1. 사이드바의 **+ 새 대화 시작**을 누릅니다. **새 대화 · 계정 관리**(New chat · Accounts) 화면이 열립니다(왼쪽 카드가 새 대화, 오른쪽 카드가 계정 관리).
2. **프로젝트 폴더**(Project folder)에 폴더 경로를 쓰거나 **찾아보기…**(Browse…)로 고릅니다. 이전에 쓴 폴더가 있으면 **최근 프로젝트** 목록에서 눌러도 됩니다. 폴더는 절대 경로여야 하고, 존재해야 하며, `/`나 홈 폴더 자체는 안 됩니다(`that folder does not exist, or is / or the home folder`). 폴더를 고르면 그 프로젝트에서 마지막에 쓴 모델·권한 모드·계정·worktree 선택이 자동으로 채워질 수 있습니다("이 프로젝트의 마지막 대화 설정을 채웠습니다.").
3. 필요하면 **모델 선택**(`default`, `haiku`, `sonnet`, `opus`), **사용할 계정 선택**(계정 카드), **권한 모드**(기본값은 "기본 (읽기만 자동 허용)")를 정합니다. 모르면 기본값 그대로 두세요. 항목 하나하나는 [새 대화](02-New-Chat)에 있습니다.
3-1. 계정 카드의 배지가 **로그인 안 됨**(Not logged in)이면 먼저 로그인해야 합니다. 카드의 **로그인 방법 가이드**를 펴서 보이는 명령을 터미널에서 실행하고 **상태 다시 확인**을 누르세요([계정](05-Accounts)). 처음에 쓰는 **기본 계정**은 터미널에서 `claude`로 로그인했다면 이미 로그인되어 있습니다.
4. **▶ 대화 시작**(Start chat)을 누릅니다(폴더가 비어 있으면 눌리지 않습니다). 방금 채우기가 일어났다면 "이 프로젝트의 설정을 방금 채웠습니다. 확인한 뒤 다시 누르세요."라고 한 번 막아 주니 값을 확인하고 다시 누릅니다. 채팅이 만들어지면 대화 화면으로 넘어갑니다.
5. 아래 입력창에 메시지를 쓰고 `Enter`로 보냅니다(`Shift+Enter`는 줄바꿈). 이때 `claude`가 시작되며, 프로젝트의 Claude Code 설정에 훅·명령 같은 위험한 항목이 있으면 먼저 **프로젝트 설정 확인**(Check the project's settings) 카드가 뜹니다. 결정한 뒤 메시지를 다시 보내라는 안내가 나옵니다("결정했습니다. 메시지를 다시 보내세요."). [권한과 프로젝트 확인](04-Permissions-and-Project-Check)을 보세요.

Claude가 권한이 필요한 도구를 쓰려 하면 **도구 실행 권한 요청**(Tool permission request) 카드가 뜨고 **✕ 거절**(Deny) 또는 **✓ 이번만 허용**(Allow once)을 기다립니다(`Esc` 거절, `Enter` 허용). 시간 제한도 자동 허용도 없습니다.

잘 안 되면 [문제 해결](24-Troubleshooting)을 보세요.

## 9. 끝내기

| 환경 | 방법 |
|---|---|
| Linux·macOS | 창의 닫기 버튼. 앱이 끝납니다 |
| Windows | 닫기 버튼은 창만 숨깁니다. 완전히 끝내려면 트레이 아이콘 오른쪽 클릭 → **종료** |
| 공통 | 저장하지 않은 파일 수정이 있으면 "저장하지 않은 수정이 있습니다. 버릴까요?"를 먼저 묻습니다(**버리기**) |
| 웹 서버 | 터미널에서 `Ctrl+C` |

끝날 때 앱은 채팅의 `claude` 프로세스와 그 자식을 모두 종료합니다. 단, 채팅이 "작업 중"이던 턴은 그 자리에서 끊깁니다. (닫은 뒤에도 "실행 중"으로 보이는 경우는 [FAQ](25-FAQ)를 보세요.)

## 10. 새 버전으로 업데이트하기

앱에는 **자동 업데이트도 업데이트 확인도 없습니다.** 직접 합니다.

1. GitHub Releases에서 새 zip과 `.sha256`을 받아 3장의 방법으로 확인합니다.
2. 실행 중인 앱을 완전히 끕니다. Windows는 트레이 아이콘의 **종료**까지 합니다. 이전 빌드(`karsenia-desktop.exe`, 또는 예전 `tenrec-desktop.exe`)가 켜져 있으면 새 앱이 시작되지 않습니다.
3. 새 zip을 **새 폴더**에 풀고(예전 폴더 위에 덮어쓰지 않아도 됩니다) 새 `.exe`/`Karsenia.app`을 실행합니다. macOS는 `Karsenia.app`을 교체합니다.
4. Windows에서 자체 서명을 썼다면 새 `.exe`는 `sign-windows.ps1`로 다시 서명해야 합니다.
5. 채팅·설정은 데이터 폴더에 그대로 남아 있으므로 그대로 보입니다. 이전 폴더는 지워도 됩니다.

데이터 폴더의 파일 형식이 새 버전에서 올라가는 경우가 있으므로(예: 예약 작업 파일은 업그레이드되면 옛 앱이 열 수 없음), **옛 버전으로 되돌리는 것은 권하지 않습니다.** 되돌려야 하면 먼저 데이터 폴더를 통째로 복사해 두세요. 앱 안에서 현재 버전은 **설정 → 정보**(About)의 "버전 …"에서 확인합니다.

## 11. 완전히 제거하기

설치되는 것이 없으므로 지우는 것도 단순합니다. 순서가 중요합니다.

1. **worktree 채팅을 먼저 정리합니다.** worktree 채팅이 있으면 그 채팅에서 **정리**(Clean up)를 눌러 작업 폴더와 브랜치 `tenrec/<id>`를 지웁니다. 데이터를 먼저 지우면 어떤 worktree가 앱 것인지 알 수 없게 됩니다([Worktree](18-Worktrees)).
2. 앱을 완전히 끕니다(Windows는 트레이 **종료**).
3. 앱 자체를 지웁니다: 압축을 푼 폴더(Windows), `Karsenia.app`(macOS), 직접 빌드한 폴더(Linux).
4. 채팅과 설정까지 없애려면 데이터 폴더를 지웁니다(`~/.local/share/tenrec` 또는 `%USERPROFILE%\.local\share\tenrec`). 추가 계정의 로그인(`accounts/<id>/`)도 이 안에 있으므로 같이 지워집니다. 계정 카드에서 계정을 삭제하면 `claude`에게 로그아웃을 요청하고 메모·스킬·기록까지 지웁니다.
5. 남은 흔적(선택): `~/tenrec-worktrees`(또는 `worktree_root`) 폴더, 프로젝트의 `.tenrec-trash/`, `.claude/settings.local.json`에 "항상 허용"으로 쓰인 규칙.

기본 계정의 Claude 로그인은 `claude` 프로그램의 것이라(`~/.claude`) 이 과정으로 지워지지 않습니다. Claude Code 자체의 제거는 별도로 하세요.

## 다음으로

- [새 대화](02-New-Chat): 새 대화 폼의 모든 항목
- [채팅 화면](03-Chat-Screen): 헤더, 입력창, 도구 카드
- [권한과 프로젝트 확인](04-Permissions-and-Project-Check): 권한 카드와 프로젝트 확인 카드
- [계정](05-Accounts): 로그인과 여러 계정
- [설정](19-Settings), [단축키와 명령](20-Shortcuts-and-Commands)
- [데이터와 개인정보](22-Data-and-Privacy), [보안](23-Security)
- [문제 해결](24-Troubleshooting), [FAQ](25-FAQ), [용어 설명](26-Glossary)
