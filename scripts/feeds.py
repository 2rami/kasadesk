#!/usr/bin/env python3
"""업데이트 피드 만들기·서명·확인.

  printf %s "$ED_KEY" | python3 scripts/feeds.py sign --tag vX.Y.Z --dmg <sha256> --msi <sha256> --assets DIR --sign-update PATH --out DIR

개인키는 GitHub environment(update-signing)의 비밀에만 있고 .github/workflows/sign-feeds.yml 이 표준 입력으로 넘긴다. 릴리스 기계
(scripts/release.py)는 돌아온 피드를 `check` 로 다시 확인하고 올린다.
"""

import argparse
import base64
import email.utils
import hashlib
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RELEASES = "https://github.com/2rami/kasadesk/releases/download"
PAGES = "https://2rami.github.io/kasadesk"
MIN_MACOS = "13.0"
NAMES = {"mac": "appcast.xml", "windows": "appcast-win.xml"}
# macOS 기본 openssl(LibreSSL)은 Ed25519 를 모른다.
OPENSSL = "/opt/homebrew/opt/openssl@3/bin/openssl"
SPKI = bytes.fromhex("302a300506032b6570032100")
SIGNATURES = b"<!-- sparkle-signatures:\n"


class Bad(Exception):
    pass


def public_key(root=ROOT, tag=None):
    if tag:
        r = subprocess.run(["git", "show", f"refs/tags/{tag}:src/update.rs"], cwd=root, capture_output=True, text=True, timeout=60)
        if r.returncode:
            raise Bad(f"태그 {tag} 의 src/update.rs 를 못 읽었다")
        text = r.stdout
    else:
        text = (root / "src/update.rs").read_text()
    return re.search(r'^pub const ED_PUBLIC_KEY: &str = "(.+)";$', text, re.M).group(1)


def publishable(version, root=ROOT):
    """지금 열쇠를 실은 버전만, 이미 나간 버전보다 낮지 않을 때만 낸다. 예전 열쇠를 실은 버전이 v2 의 첫 피드가 되면 예전 주소가 그
    버전에 멈춰, 깔린 앱이 새 열쇠를 영영 못 받는다."""
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise Bad("버전 모양이 X.Y.Z 가 아니다")
    if public_key(root, f"v{version}") != public_key(root):
        raise Bad(f"v{version} 에 박힌 공개키가 지금 것과 다르다")
    numbers = lambda v: tuple(int(n) for n in v.split("."))
    for name in NAMES.values():
        path = root / "docs/v2" / name
        out = re.search(r"<sparkle:version>([\d.]+)</sparkle:version>", path.read_text()) if path.exists() else None
        if out and numbers(version) < numbers(out.group(1)):
            raise Bad(f"{name} 에 이미 {out.group(1)} 이 나갔다 — {version} 으로 되돌리지 않는다")


def asset(platform, version):
    return f"KasaDesk-{version}-" + ("macos-arm64.dmg" if platform == "mac" else "windows-x86_64.msi")


def render(platform, version, signature, length, base):
    windows = platform == "windows"
    os_attr = ' sparkle:os="windows"' if windows else ""
    minimum = "" if windows else f"\n      <sparkle:minimumSystemVersion>{MIN_MACOS}</sparkle:minimumSystemVersion>"
    return f"""<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>KasaDesk</title>
    <link>{base}/{NAMES[platform]}</link>
    <item>
      <title>{version}</title>
      <pubDate>{email.utils.formatdate(usegmt=True)}</pubDate>
      <sparkle:version>{version}</sparkle:version>
      <sparkle:shortVersionString>{version}</sparkle:shortVersionString>{minimum}
      <enclosure url="{RELEASES}/v{version}/{asset(platform, version)}"{os_attr} sparkle:edSignature="{signature}" length="{length}" type="application/octet-stream"/>
    </item>
  </channel>
</rss>
"""


def verified(content, signature, public):
    try:
        key, sig = base64.b64decode(public, validate=True), base64.b64decode(signature, validate=True)
    except ValueError:
        return False
    if len(key) != 32 or len(sig) != 64:
        return False
    with tempfile.TemporaryDirectory() as d:
        pem, sig_file, data = Path(d, "key.pem"), Path(d, "sig"), Path(d, "data")
        pem.write_text("-----BEGIN PUBLIC KEY-----\n" + base64.b64encode(SPKI + key).decode() + "\n-----END PUBLIC KEY-----\n")
        sig_file.write_bytes(sig)
        data.write_bytes(content)
        r = subprocess.run([OPENSSL, "pkeyutl", "-verify", "-pubin", "-inkey", pem, "-rawin", "-in", data, "-sigfile", sig_file],
                           capture_output=True, text=True, timeout=120)
    return r.returncode == 0 and "Signature Verified Successfully" in r.stdout


def feed_signed(raw, public):
    """앱과 같은 규칙(Sparkle 2.9.3) — 마지막 서명 블록 앞의 바이트 전부가 서명 대상이다."""
    at = raw.rfind(SIGNATURES)
    end = raw.find(b"-->", at)
    if at < 0 or end < 0:
        return False
    lines = raw[at + len(SIGNATURES):end].decode(errors="replace").splitlines()
    fields = {name.strip(): value.strip() for name, _, value in (line.partition(":") for line in lines)}
    return fields.get("length") == str(at) and verified(raw[:at], fields.get("edSignature", ""), public)


def check(platform, raw, version, package, public, signed=True):
    """피드가 이 버전의 바로 그 파일을 가리키고, 파일과(맥은 피드 자체도) 이 공개키로 풀리는지 본다."""
    text = raw.decode()
    found = re.findall(r'<enclosure url="([^"]+)".* sparkle:edSignature="([^"]+)" length="(\d+)"', text)
    if text.count("<item>") != 1 or len(found) != 1 or f"<sparkle:version>{version}</sparkle:version>" not in text:
        raise Bad(f"{NAMES[platform]} 에 {version} 항목이 하나가 아니다")
    url, signature, length = found[0]
    content = Path(package).read_bytes()
    if url != f"{RELEASES}/v{version}/{asset(platform, version)}" or int(length) != len(content):
        raise Bad(f"{NAMES[platform]} 의 주소나 길이가 {asset(platform, version)} 와 다르다")
    if not verified(content, signature, public):
        raise Bad(f"{asset(platform, version)} 의 서명이 앱에 박힌 공개키로 안 풀린다")
    if signed and not feed_signed(raw, public):
        raise Bad(f"{NAMES[platform]} 자체의 서명이 앱에 박힌 공개키로 안 풀린다 — 맥 앱이 거절한다")


def sign_update(tool, key, path, *flags):
    r = subprocess.run([tool, *flags, "--ed-key-file", "-", path], input=key, capture_output=True, text=True, timeout=120)
    if r.returncode:
        raise Bad(f"{Path(path).name} 서명 실패(코드 {r.returncode})")
    return r.stdout.strip()


def sign(tag, digests, assets, tool, key, out):
    version = tag.removeprefix("v")
    publishable(version)
    if not key.strip():
        raise Bad("서명 열쇠가 비어 있다")
    public = public_key()
    out.mkdir(parents=True, exist_ok=True)
    for platform, digest in digests.items():
        package = assets / asset(platform, version)
        # 서명을 부른 릴리스 기계가 본 바로 그 파일에만 서명한다. dmg 는 그 기계가 구운 것이고, MSI 는 굽는 러너를 믿는다.
        if hashlib.sha256(package.read_bytes()).hexdigest() != digest:
            raise Bad(f"{package.name} 의 sha256 이 릴리스 기계가 알려 준 값과 다르다")
        path = out / NAMES[platform]
        path.write_text(render(platform, version, sign_update(tool, key, package, "-p"), package.stat().st_size, f"{PAGES}/v2"))
        sign_update(tool, key, path)
        check(platform, path.read_bytes(), version, package, public)
        print(f"{path.name} {version} 서명 확인")


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("command", choices=["sign"])
    ap.add_argument("--tag", required=True)
    ap.add_argument("--dmg", required=True)
    ap.add_argument("--msi", required=True)
    for name in ("--assets", "--sign-update", "--out"):
        ap.add_argument(name, required=True, type=Path)
    a = ap.parse_args()
    try:
        sign(a.tag, {"mac": a.dmg, "windows": a.msi}, a.assets, a.sign_update, sys.stdin.read(), a.out)
    except (Bad, OSError) as e:
        sys.exit(f"[feeds] 멈춤: {e}")
