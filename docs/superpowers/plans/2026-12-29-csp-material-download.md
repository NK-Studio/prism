# CLIP STUDIO 소재 다운로드 연동 구현 계획

**목표:** 소재 패널에서 "다운로드 필요" 소재를 CLIP STUDIO에 넘기고, 파일이 도착하면 체크된 "준비됨"으로 바꾼다.

**구조:** io가 파일 상태를 읽고, engine이 읽기 전용 명령으로 내보내고, ui가 대기 목록과 2초 주기 확인을 맡는다.
다운로드 UI는 새 모듈 `csp_download_ui.rs`에 두어 이미 큰 `csp_library_ui.rs`를 덜 늘린다.

**설계:** [2026-12-29-csp-material-download-design.md](../specs/2026-12-29-csp-material-download-design.md)

**실행 방식:** 이 세션에서 직접 순서대로. 커밋은 사용자가 요청할 때 한다.

## 공통 제약

- 서버, 계정, 쿠키를 쓰지 않고 CLIP STUDIO 폴더에 쓰지 않는다.
- 가져오기는 항상 사용자가 직접 누른다. 도착해도 문서와 라이브러리는 바뀌지 않는다.
- 링크 `clipstudio://www.clip-studio.com/showstart/materiallist`, 확인 주기 2초, 제한 30분, 한 번에 최대 256개.
- 비테스트 코드는 패닉하지 않는다. 사용자 문구는 `tl!`과 `ko.tsv`를 쓴다.

## 놓치기 쉬운 입력

1. 받는 도중(본체와 `cloud_husk.dat`이 함께 있음, 크기가 늘어남): 도착으로 보지 않는다. (작업 1, 3)
2. 대기 중 새로고침이나 폴더 변경: 대기는 새로고침을 견디고, 폴더를 바꾸면 비워진다. (작업 3)
3. 준비된 소재와 받을 소재를 함께 선택: 각 버튼이 자기 몫만 처리하고 나머지 체크는 남는다. (작업 3)
4. 링크를 열 수 없음: 오류만 표시하고 대기로 바꾸지 않는다. (작업 3)
5. 카탈로그에서 사라진 id: 다른 소재의 확인을 막지 않는다. (작업 1, 2)

## 작업 1: io 도착 확인

파일: `crates/io/src/sut/library.rs`, `library_tests.rs`

- [x] 테스트 `download_state_follows_the_files`: 파일 없음 → `Absent`, husk와 본체 → `Partial`, husk 삭제 → `Present { bytes }`, 모르는 id → `Unknown`
- [x] 테스트: 없는 폴더는 `Err`, 읽기만 하고 파일을 바꾸지 않음
- [x] 구현: `pub enum DownloadState { Unknown, Absent, Partial, Present { bytes: u64 } }`,
  `pub fn download_states(root: &Path, uuids: &[String]) -> Result<Vec<DownloadState>>` (입력 순서 유지)
- [x] `cargo test -p prism-io library`

## 작업 2: engine 명령

파일: `crates/engine/src/csp_library_cmds.rs`

- [x] 테스트: 잘못된 `uuids`/`root`는 `Err`, 정상이면 `{materials:[{uuid,state,bytes}]}`
- [x] 구현: `brush.cspLibrary.downloadStatus {uuids(1~256), root?}`, `journal: false`, `state`는 `unknown|absent|partial|present`
- [x] `cargo test -p prism-engine csp_library`, `panic_hunt`

## 작업 3: 패널

파일: 새 `crates/ui-egui/src/csp_download_ui.rs`와 `csp_download_ui_tests.rs`, 수정 `csp_library_ui.rs`, `lib.rs`, `menus.rs`

- `Waiting { uuid, name, since, bytes }`, `CspLibraryState.waiting: Vec<Waiting>`
- UI 명령 `brush.cspLibrary.download {uuids}`, `brush.cspLibrary.cancelDownload {uuids?}` (없으면 전부)
- `tick(app, ctx)`를 `update_ui::tick` 옆에서 부르고, 시각을 받는 `poll(app, now)`를 테스트한다.
- [x] 테스트: 버튼 분리, 대기 전환과 이름 복사, 두 번 같은 크기여야 도착, 도착 시 체크만 되고 가져오지 않음, 취소, 30분 초과, 링크 실패 (폴더 변경 시 대기 비우기는 구현했지만 테스트는 없음)
- [x] 구현: `inCloud` 행 체크 허용, 대기 행의 "이름 복사"·"대기 취소" 단추, 하단 "n개 다운로드"
- [x] `cargo test -p prism-ui-egui csp_`

## 작업 4: 마무리

- [x] `ko.tsv`, `docs/sut-brushes.md`, `docs/control-protocol.md`, `log/devlog.md`
- [x] 건드린 크레이트 test, clippy, `xtask layers`, `fmt --check` (화면은 오프스크린 대신 실제 앱에서 확인)
- [x] RustRover로 실제 앱을 실행해 소재 한 개로 확인(구름 버튼은 사용자가 누름)
