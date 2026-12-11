# 세션 CLI 0단계 실험 결과 (2026-12-11)

`docs/session-cli-plan.md` 0단계. 실험은 임시 폴더에서 했고, 열려 있는 세션의 대화는 건드리지 않았다.
버전: claude 2.1.345, codex-cli 0.175.0, gemini-cli 0.73.0(로그인 없이 도움말·소스만).

## claude

| 확인 | 결과 |
|---|---|
| `--session-id U --model haiku --effort low`로 시작 → `--resume U` | 모델은 되살림(haiku), effort는 안 되살림(low → medium) |
| 화면(TUI)에서 `--resume U` | 상태 줄에 Haiku 5.5. 화면에서도 모델을 되살림 |
| `--resume U --effort low` | 모델 그대로, effort low. 덮어쓰기 됨 |
| 기록이 있는 U로 `--session-id U` 다시 | `Error: Session ID … is already in use.` (예전 실험과 같음) |
| TUI에서 `/model sonnet` 뒤 다음 메시지 없이 `/exit` → `--resume U` | haiku로 이어 감. `/model`은 기록에 `<command-name>/model</command-name>`·`<command-args>sonnet</command-args>`로만 남고, 이어 갈 때 claude는 마지막 assistant 메시지의 모델을 쓴다 |

- 기록: `<CLAUDE_CONFIG_DIR 또는 ~/.claude>/projects/<폴더>/<id>.jsonl`. assistant 줄의 `message.model`과 줄 맨 위 `effort`.
- 주의: `/model`은 그 대화만이 아니라 claude 전체 기본 모델(`~/.claude/settings.json`의 `model`)도 바꾼다. 이 실험에서 바뀐 값을
  `opus`로 되돌렸다.

## codex

| 확인 | 결과 |
|---|---|
| 기록 파일 이름 | `<CODEX_HOME 또는 ~/.codex>/sessions/YYYY/MM/DD/rollout-<시작 시각>-<대화 id>.jsonl`. 이어서 하기는 같은 파일 끝에 붙는다 (새 파일 없음) |
| `-m gpt-6-luna -c model_reasoning_effort=low`로 시작 → `exec resume <id>` | 모델·effort 둘 다 안 되살림 (설정 기본 gpt-6.1-sol·high) |
| 화면에서 `codex resume <id>` | 상태 줄 "GPT-6.1-Sol default". 화면에서도 안 되살림 |
| `resume <id> -m … -c model_reasoning_effort=low` | 덮어쓰기 됨 (`turn_context`에 반영) |
| `-c developer_instructions="… PANE-x …"` | 기록 파일 앞쪽(developer 메시지)에 남는다. 채팅 주소(`-c mcp_servers…url`)는 남지 않는다 |
| 이어서 하기에서 다른 `developer_instructions` | 새로 남지 않는다 (대화를 만들 때만) |
| 화면에서 `/new` (어디서 열지 묻는 창에서 "현재 worktree") | 새 대화 파일이 생기고 같은 `developer_instructions`(표시)가 남는다 |
| 메시지 없이 띄웠다 끔 | 기록 파일이 생기지 않는다 |
| `-c hooks.SessionStart=…` | 신뢰하지 않은 훅이라 돌지 않음. 신뢰 우회 옵션은 쓰지 않았다 |

- 모델·effort 기록: `turn_context`의 `model`·`effort`, `thread_settings_applied`의 `thread_settings.model`·`reasoning_effort`.
- 화면에서 `/model`로 gpt-6-luna·medium을 고르고 메시지 없이 `/quit` (리뷰 #628 확인 질문): `turn_context`는 그대로(gpt-6.1-sol·
  high)이고 `thread_settings_applied`에 gpt-6-luna·medium이 남았다. `/model`은 `~/.codex/config.toml`의 `model`·
  `model_reasoning_effort`도 바꿔서, 실험 뒤 백업으로 되돌렸다.
- 확인하지 못한 것: 화면 안 `/resume`으로 다른 대화로 옮긴 경우, Windows 경로.

## gemini (로그인 없이 도움말·소스만)

- 대화: `--session-id <UUID>`로 새로 시작, `--resume <uuid | 번호 | latest>`로 이어 감 (소스의 오류 문구). claude와 같은 방식.
- 모델 `-m`. effort에 해당하는 플래그는 없고 설정의 `thinkingBudget`·`thinkingLevel`.
- 읽기 전용: `--approval-mode plan` ("read-only mode").
- 채팅(MCP): 창마다 주는 플래그가 없다. 설정 파일 경로 환경 변수 `GEMINI_CLI_SYSTEM_SETTINGS_PATH`로 창마다 설정 파일을 줄 수 있어
  보인다. 역할 글: `GEMINI_SYSTEM_MD`는 시스템 프롬프트 전체를 바꿔 쓰지 않는 편이 낫다. 다른 방법은 확인하지 못했다.
- 확인하지 못한 것 (로그인 필요): 실제 이어서 하기, 기록 위치와 모델이 남는 곳, 창마다 설정 파일로 MCP 붙이기.

## 계획에 주는 영향

1. claude: 이어 갈 때 `--effort`를 기록의 마지막 값으로 준다. 모델은 claude가 되살리지만, `/model` 뒤 메시지 없이 끈 경우를 위해
   기록을 거꾸로 읽어 `/model` 명령과 assistant 모델 중 나중 것을 `--model`로 준다. `fresh` 창은 기록이 있으면 `--resume`.
2. codex: 모델·effort 둘 다 ddak이 준다 (`turn_context`와 `thread_settings_applied` 중 나중 줄의 값).
3. codex 대화 id: 창마다 표시(채팅 키 `sid`)를 역할 글에 넣고, 창을 띄운 뒤 생긴 기록 파일 중 그 표시가 든 가장 새 파일을 그
   창의 대화로 본다. 도구를 부르기 전과 `/new` 뒤의 한계가 없어진다. 표시가 든 파일이 없으면 대화가 없었으므로 새로 시작해도
   잃는 것이 없다.
4. 남는 불확실: 화면 안 `/resume`으로 다른 대화로 옮기고 도구를 부르지 않은 경우, ddak 밖에서 같은 폴더에 띄운 codex. 이 경우만
   "정확한 id를 얻지 못하는 경우의 처리"(사용자에게 묻기)로 남긴다.
5. gemini: 이어서 하기는 claude 방식으로 될 것으로 보이나, 채팅 연결과 역할 글은 로그인 뒤 확인해야 한다.
