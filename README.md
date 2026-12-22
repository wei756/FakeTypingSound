# FakeTypingSound

방송에서 실제 타이핑 리듬을 가리기 위한 Windows용 포터블 앱입니다. 키를 누를 때마다 직접 녹음한 타건음을 무작위 간격으로 1~3회 재생합니다. 키를 길게 눌러도 반복되지 않습니다.

[Windows x64 릴리스](https://github.com/wei756/FakeTypingSound/releases)에서 ZIP 파일을 받아 압축을 풀고 **FakeTypingSound.exe**를 실행하세요.

> **방송 전 확인**<br>
> 앱 창을 닫고 테스트 녹화로 타건음이 송출되는지 확인하세요. 마이크에 들어가는 실제 키보드 소리는 그대로 들리므로 입력 내용 추론을 완전히 막을 수는 없습니다.

## 처음 사용하기

| 1. 녹음 준비 | 2. 마이크 선택 |
| --- | --- |
| ![첫 화면의 타건음 녹음하기 버튼](docs/screenshots/welcome.jpg) | ![입력 장치 선택과 마이크 미리 듣기](docs/screenshots/microphone.jpg) |
| **타건음 녹음하기**를 누르세요. | 마이크를 고르고 **미리 듣기**로 입력을 확인한 뒤 **녹음 시작**을 누르세요. |

| 3. 배경 소음 측정 | 4. 타건음 녹음 |
| --- | --- |
| ![조용히 기다리는 단계의 녹음 시작 버튼](docs/screenshots/quiet.jpg) | ![키보드 그림과 타건음 녹음 시작 버튼](docs/screenshots/typing.jpg) |
| **녹음 시작**을 누르고 3초 카운트다운이 끝나면 **5초 동안** 조용히 기다리세요. | **타건음 녹음 시작**을 누르세요. 3초 뒤부터 **8초 동안** 여러 키를 0.3~0.5초 간격으로 하나씩 누르세요. |

| 5. 확인하고 저장 | 6. 재생 설정 |
| --- | --- |
| ![녹음본 미리듣기와 다시 녹음하기, 녹음 완료 버튼](docs/screenshots/review.jpg) | ![타건음 재생 스위치와 볼륨, Windows 자동 실행 설정](docs/screenshots/playback.jpg) |
| **녹음본 미리듣기**로 확인한 뒤 **녹음 완료**를 눌러 저장하세요. 소리가 겹쳤다면 **다시 녹음하기**를 선택하세요. | **키를 누를 때 타건음 재생**을 켜고 볼륨을 맞추세요. 필요하면 **Windows 로그인 시 자동 실행**도 켜세요. |

## 사용 팁

- **트레이** — 창을 닫아도 재생됩니다. 트레이의 키캡 아이콘을 클릭하면 설정이 열리고, 우클릭하면 앱을 종료할 수 있습니다.
- **저장 위치** — 실행 파일 옆 `data/strikes.fts`에 분리한 모노 타건음이, `data/settings.json`에 설정이 저장됩니다. 묵음과 전체 녹음 원본, 키 입력 기록은 파일로 남기지 않습니다.
- **녹음본 삭제** — 메인 화면에서 **녹음본 삭제 → 전체 삭제**를 누르면 설정은 유지되고 처음 녹음하기 전으로 돌아갑니다.

<details>
<summary>소스에서 빌드하기</summary>

Windows x64에서 Rustup, Visual Studio C++ 빌드 도구, Windows SDK를 설치한 뒤 프로젝트 폴더에서 실행하세요.

```powershell
cargo test --release --locked --target x86_64-pc-windows-msvc
.\package.ps1
```

배포 스크립트가 사용자 경로를 치환하고 검사합니다. 배포할 때는 개인 녹음이 들어 있을 수 있는 `dist` 폴더 전체 대신 `dist/FakeTypingSound-Windows-x64.zip`만 공유하세요.

</details>

## 라이선스

FakeTypingSound는 [GNU 일반 공중 사용 허가서 제3판 또는 이후 버전](LICENSE)(`GPL-3.0-or-later`)으로 배포합니다. 외부 라이브러리의 라이선스는 포터블 ZIP의 `THIRD-PARTY-NOTICES.txt`에서 확인할 수 있습니다.
