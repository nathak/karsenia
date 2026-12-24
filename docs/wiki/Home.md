# Karsenia 사용 설명서

**Karsenia**는 [Claude Code](https://claude.com/claude-code)를 위한 데스크톱형 호스트입니다. 터미널에서는 한눈에 보이지 않는 것(권한 요청, 여러 계정, 사용량과 비용, 메모와 스킬, git worktree 채팅, 모든 채팅을 한 화면에 모은 보드)을 채팅 창에 더합니다. 이 위키는 앱의 모든 화면, 버튼, 설정을 하나씩 설명하는 사용 설명서입니다.

- 이 설명서의 기준: 릴리스 **0.1.11**과 그 뒤 `main`의 변경(아직 릴리스 전인 것은 본문에 적음)(라이선스: 소스 코드 MIT). 최신 릴리스는 [Releases](https://github.com/nathak/karsenia/releases/latest)에서 받습니다.
- 처음이라면 아래 "5분 시작"만 따라 해 보고, 필요할 때 각 페이지를 찾아보세요.
- 모든 내용은 소스 코드와 문서에서 확인한 것입니다. 확인하지 못한 부분은 본문에 **(코드로 확인하지 못함)** 이라고 적었습니다.
- 한국어 UI 기준으로 썼고, 영어 UI의 이름은 처음 나올 때 괄호로 함께 적었습니다. 영어로 된 소개는 저장소의 [README](https://github.com/nathak/karsenia#readme)에 있습니다.

## 5분 시작

1. [Claude Code](https://claude.com/claude-code)를 설치하고 터미널에서 한 번 `claude`로 로그인합니다.
2. [Releases](https://github.com/nathak/karsenia/releases/latest)에서 내 운영체제의 zip을 받고 `.sha256`으로 확인한 뒤 풉니다. ([설치와 처음 실행](01-Install-and-First-Run))
3. `karsenia-desktop.exe`(Windows) 또는 `Karsenia.app`(macOS, 실험적)을 엽니다. 처음에는 보안 경고가 뜰 수 있습니다. ([문제 해결](24-Troubleshooting))
4. **새 대화 시작**을 누르고 프로젝트 폴더를 골라 시작합니다. ([새 대화](02-New-Chat))
5. 메시지를 보냅니다. Claude가 도구를 실행하려 하면 권한 창이 클릭을 기다립니다. ([권한과 프로젝트 확인](04-Permissions-and-Project-Check))

## 목차

### 시작하기
- [1. 설치와 처음 실행](01-Install-and-First-Run)
- [2. 새 대화](02-New-Chat)
- [3. 채팅 화면](03-Chat-Screen)
- [4. 권한과 프로젝트 확인](04-Permissions-and-Project-Check)

### 계정, 제공자, 비용
- [5. 계정](05-Accounts)
- [6. 제공자와 게이트웨이](06-Providers-and-Gateways)
- [7. 사용량, 비용, 예산](07-Usage-Cost-Budgets)
- [8. 알림과 트레이](08-Notifications-and-Tray)

### 기억하고 찾고 예약하기
- [9. 메모리](09-Memory)
- [10. 스킬](10-Skills)
- [11. 검색과 가져오기](11-Search-and-Import)
- [12. 예약](12-Schedule)

### 프로젝트와 병렬 작업
- [13. 파일](13-Files)
- [14. 팀과 워크벤치](14-Team-Workbench)
- [15. 라이브 보기](15-Live-View)
- [16. VHDB](16-VHDB)
- [17. 보드](17-Board)
- [18. 작업 트리(worktree)](18-Worktrees)

### 설정과 참고
- [19. 설정](19-Settings)
- [20. 단축키와 명령](20-Shortcuts-and-Commands)
- [21. 웹 화면](21-Web-UI)
- [22. 데이터와 개인정보](22-Data-and-Privacy)
- [23. 보안](23-Security)
- [24. 문제 해결](24-Troubleshooting)
- [25. 자주 묻는 질문](25-FAQ)
- [26. 용어집](26-Glossary)

## 알아 두세요

- Karsenia는 **샌드박스가 아닙니다.** Claude Code를 통해 명령을 실행할 수 있으니 터미널처럼 다루고, 신뢰하는 프로젝트만 여세요. ([보안](23-Security))
- 앱 자체에는 분석, 충돌 보고, 업데이트 확인이 없고 외부로 나가는 통신은 Claude Code가 합니다. ([데이터와 개인정보](22-Data-and-Privacy))
- Windows 프로그램은 아직 **서명되어 있지 않습니다.** macOS 앱은 실험적이며 Mac에서 실행해 본 적이 없습니다.
- 문제나 제안은 저장소의 [Issues](https://github.com/nathak/karsenia/issues)에 남겨 주세요. 보안 문제는 [SECURITY.md](https://github.com/nathak/karsenia/blob/main/SECURITY.md)의 방법을 따르세요.
