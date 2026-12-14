<p align="center">
  <img src="docs/readme/icon.webp" width="112" alt="">
</p>

<h1 align="center">KasaDesk</h1>

<p align="center">카사넷으로 다른 기기의 화면을 보고 조작하는 뷰어.</p>

<p align="center">
  <a href="https://github.com/2rami/kasadesk/releases/latest"><img src="https://img.shields.io/github/v/release/2rami/kasadesk?style=flat-square&label=release&color=19B7F2&labelColor=141414" alt="릴리스"></a>
  <img src="https://img.shields.io/badge/macOS%20%C2%B7%20Windows-DCF26A?style=flat-square&labelColor=141414" alt="macOS · Windows">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/2rami/kasadesk?style=flat-square&color=FBFAF6&labelColor=141414" alt="MIT 라이선스"></a>
</p>

<p align="center">
  <a href="https://kasa.page">웹사이트</a> ·
  <a href="https://kasa.page/#launcher">다운로드</a> ·
  <a href="README.md">English</a>
</p>

카사데스크(KasaDesk)는 다른 컴퓨터의 화면을 띄워 앉은 자리에서 그 컴퓨터를 쓰게 해 준다. 같은 KASA 계정으로 로그인한 컴퓨터들이 3D 방의 책상 위에 놓이고, 저마다 지금 화면을 보여 준다. 하나를 누르면 그 화면이 열린다. 카사텀 화면 공유를 따로 떼어 낸 뷰어라서 카사텀이 다시 켜지는 동안에도 화면이 끊기지 않는다.

## 설치

[카사런처](https://kasa.page/#launcher)로 설치하는 게 가장 쉽다. 설치와 업데이트를 맡는다.

직접 받으려면 [Releases](https://github.com/2rami/kasadesk/releases/latest)에서 고른다.

| 플랫폼 | 파일 |
|---|---|
| macOS (Apple Silicon) | `KasaDesk-<버전>-macos-arm64.dmg`, 열어서 응용 프로그램 폴더로 옮긴다 |
| Windows (x64) | `KasaDesk-<버전>-windows-x86_64.msi` |

KASA 계정으로 로그인하면 그 계정에 등록된 컴퓨터가 목록에 뜬다. 들어갈 컴퓨터에는 카사텀이 켜져 있고 같은 계정으로 로그인돼 있어야 한다. 꺼져 있거나 연결이 끊긴 컴퓨터는 오프라인으로 남는다. 로그인 전에는 이 컴퓨터의 카사텀 명부를 쓴다.

앱이 스스로 업데이트도 한다. macOS에서는 Sparkle이 한 시간마다 새 판을 확인해 받아 두었다가 앱을 끌 때 바꿔 끼운다. 앱 메뉴의 **업데이트 확인…** 을 누르면 바로 설치한다. Windows에서는 한 시간마다 확인해 새 MSI의 서명을 검사한 뒤 고르기 화면에 칩을 띄운다. 칩을 누르거나 앱을 끄면 설치된다.

## 방

고르기 화면은 강변 도시를 내려다보는 방이다. 노트북과 데스크톱은 자작나무 책상에 놓이고, 맥미니는 저마다 Studio Display가 놓인 책상을 따로 받는다. 시야 안의 연결된 컴퓨터는 모두 지금 화면을 보여 준다. 거리에 따라 15, 24, 30fps를 요청하고, 보이는 화면이 많으면 요청량을 낮추고, 시야 밖의 화면은 전송을 쉰다. 카사데스크를 띄운 컴퓨터도 방에 보이지만, 누른다고 원격 보기로 들어가지는 않는다.

창밖에는 [Open-Meteo](https://open-meteo.com/)에서 받은 서울의 지금 날씨가 그려지고 15분마다 바뀐다. 비, 눈, 안개, 뇌우까지 그린다.

`W` `A` `S` `D`로 움직이고, 휠로 앞뒤를 오가고, 오른쪽 버튼을 누른 채 끌어 둘러본다. `Home`은 처음 시점으로 돌아가고 `R`은 날씨 움직임을 멈춘다. 컴퓨터를 누르거나 `Enter`를 누르면 그 화면이 열린다.

## 원격 보기

**조작 중** 을 누르면 조작과 보기 전용 사이를 오간다. 영상 위아래에 검은 여백이 있을 때 포인터를 위로 밀면 원격 화면 맨 윗줄에 붙어서 메뉴 막대나 독을 열 수 있고, 아래로 밀면 맨 아랫줄에 붙는다. **입력 표시** 를 켜면 보낸 클릭, 드래그, 스크롤, 단축키가 화면에 잠깐 뜬다.

상대 컴퓨터의 카사텀은 카사데스크에 화면 전용 키를 준다. 화면을 보고 조작할 수는 있지만 포트 포워딩은 열 수 없다.

## 전원

본체의 전원 버튼이나 **전원** 칩을 누르면 그 컴퓨터를 깨운다. 컴퓨터마다 깨우는 방법은 상태 폴더의 `wake.json`에 적는다. 상태 폴더는 macOS에서 `~/Library/Application Support/kasaterm/desk`, Windows에서 `%LOCALAPPDATA%/kasaterm/desk`다. 키는 계정 기기 ID나 카사넷 노드 ID다.

```json
{
  "desktop-id": { "mac": "02:11:22:33:44:55", "broadcast": "192.168.1.255" },
  "another-desktop-id": { "program": "/absolute/path/to/wake-pc", "args": ["on"] }
}
```

Wake-on-LAN은 같은 LAN 안에서만 되고, PC의 펌웨어와 유선 랜에서 WoL이 켜져 있어야 한다. 밖에서 깨울 때는 `program`에 쓰던 켜기 도구를 적는다.

## 조명과 LCD

이 기능은 HYTE Y60으로 맞춘 PC 한 대를 기준으로 만들었다. 그 Windows PC에서 [RGB Control](https://github.com/2rami/rgb-control)이 돌고 카사텀이 로그인돼 있으면, 방에 팬 여섯 개가 달린 본체가 나타난다. 본체를 누르거나 `L`을 누르면 조명판이 열린다.

- 팬: 효과 11가지 중 하나, 단색과 숨쉬기 효과의 색, 켜기와 끄기.
- GPU와 램: NEPTUNE 카드와 Trident Z5 두 개의 고정 색. GPU 온도와 사용률도 보인다.
- Logitech G560: 위성 스피커 두 대에 같은 고정 색.
- Philips Hue: 방이나 구역마다 전원, 밝기, 장면, 색. PC 색을 따라가게 할 수도 있다.
- Kraken LCD: 상태판, PC 색, 미러, 유튜브 링크 중 하나. 수온과 펌프, 팬 RPM도 보인다.

화면: [팬](docs/screenshots/pc-light.webp) · [GPU](docs/screenshots/gpu-light.webp) · [램](docs/screenshots/ram-light.webp) · [G560](docs/screenshots/g560.webp) · [Hue](docs/screenshots/hue-room.webp) · [Kraken](docs/screenshots/kraken-screen.webp)

예전 브리지로 SSH 페어링한 PC도 그대로 쓸 수 있다. [RGB Control과 카사데스크](https://github.com/2rami/rgb-control/blob/master/KasaDesk.md)를 본다.

## 기기 모형

Apple과 Dell이 제품 페이지에 올린 3D 모델로 컴퓨터를 그릴 수 있다. Python 3과 Blender 4.4 이상이 깔린 상태에서 저장소 루트에서 아래를 실행하고 카사데스크를 연다.

```sh
python3 scripts/prepare-models.py
```

스크립트는 [scripts/official-models.json](scripts/official-models.json)에 적힌 원본을 받아 SHA-256을 확인하고 메시와 텍스처를 변환한다. Blender 경로는 `--blender`로 준다. 모델은 macOS에서 `~/Library/Application Support/KasaDesk/Models`, Windows에서 `%LOCALAPPDATA%/KasaDesk/Models`에 들어가고, `KASADESK_MODEL_DIR`을 주면 그 폴더를 쓴다.

맞는 모델이 없어도 이름으로 짐작해 MacBook Pro, Mac mini, 모니터 모형으로 보여 준다. 조립 PC를 연결하려면 모델 폴더에 `bindings.json`을 둔다. 키는 카사넷이나 계정 기기 ID, 또는 명부 이름이다.

```json
{
  "작업용 PC": { "display": "aw3821dw", "case": "hyte-y60" },
  "작업용 맥북": { "computer": "m4" }
}
```

## 모바일

[`mobile/`](mobile/README.md)에는 iPhone, iPad, Android용 Flutter 앱인 카사데스크 모바일이 있다. 같은 방과 기기 목록, 직접 터치와 트랙패드 방식의 원격 보기, 한글 키보드, 조명판을 쓸 수 있다. 스토어 배포는 없으니 그 폴더에서 직접 빌드한다.

## 소스에서 빌드

`kasa-castview`, `kasa-net`, `kasa-gridview` 같은 공용 크레이트는 카사텀 서브모듈의 고정 커밋에서 받는다. 카사텀 글꼴은 Git LFS에 있어서 따로 받아야 한다.

```sh
git clone --recurse-submodules https://github.com/2rami/kasadesk
cd kasadesk
git -C kasaterm lfs pull --include="crates/kasa-gridview/assets/fonts/*"
cargo run                          # 개발 실행
./scripts/bundle-mac.sh            # dist/KasaDesk.app, 서명 인증서가 없으면 ad-hoc 서명
pwsh scripts/windows/package.ps1   # dist/KasaDesk-<버전>-windows-x86_64.msi
```

뷰어 규약은 카사텀의 [docs/screen-service-split.md](https://github.com/2rami/kasaterm/blob/main/docs/screen-service-split.md)에 있다.

## 라이선스

[MIT](LICENSE). 강변 배경과 창밖 날씨 효과의 출처는 [assets/river-sunshower.md](assets/river-sunshower.md)에 있다.

<p align="center"><sub>
  <a href="https://kasa.page">kasa.page</a> ·
  <a href="https://kasa.page/terms/">이용약관</a> ·
  <a href="https://kasa.page/privacy/">개인정보처리방침</a> ·
  <a href="mailto:support@kasa.page">support@kasa.page</a>
</sub></p>
