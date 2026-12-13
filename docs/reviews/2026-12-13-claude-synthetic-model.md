# claude 이어서 하기가 `--model <synthetic>`으로 뜸 (2026-12-13)

## 증상

ddak 프로젝트의 dev 창(claude)이 앱을 다시 켠 뒤 `claude --resume <id> … --model <synthetic> --effort high`로 떴다
(실행 중인 프로세스의 명령줄로 확인). 그 창에서 보낸 메시지는 "There's an issue with the selected model (<synthetic>)"
(`error: model_not_found`)로 실패했고, 사용자가 `/model`로 다시 골라야 했다.

## 원인

- 모델 보충(`convo.rs` `claude_model`)은 대화 기록을 끝에서부터 읽어 마지막 assistant 줄의 `message.model`을 쓴다.
- claude는 API 오류·중단 안내도 assistant 줄로 남긴다. 그 줄의 모델은 `<synthetic>`이고 `isApiErrorMessage: true`다.
  이 대화 기록에 그런 줄이 12개 있었다 (`"model":"<synthetic>"`).
- 마지막 assistant 줄이 오류 줄이면 `--model <synthetic>`을 붙인다. 그러면 첫 메시지가 `model_not_found`로 실패하고, 그 실패도
  `<synthetic>` 줄로 남아 다음에 다시 켜도 같은 일이 되풀이된다.

## 수정

- `claude_model`: assistant 줄 중 모델이 `<synthetic>`이거나 `isApiErrorMessage`가 true인 줄은 모델·effort 모두 건너뛴다. 그
  앞의 실제 응답 줄에서 읽는다. 오류 줄뿐이면 값이 없어 설정의 모델을 그대로 쓴다 (지금 규칙).
- spec "모델 보충"에 한 문장.

## 확인

- `cargo test` 129개 통과. `claude_last_model`에 넣은 검사: 실제 응답 뒤에 오류 줄·`<synthetic>` 줄·`isApiErrorMessage`인
  다른 모델 줄이 있으면 앞의 실제 모델·effort, 오류 줄뿐이면 None.
- 건너뛰기를 끄면 (`synthetic = false`) 이 검사가 실패한다 (`claude-x`/`max`를 읽음, 확인함).
