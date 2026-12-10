"""Builds Python wheels that carry the native lexiploy binary, so `pip install lexiploy` works.

    python3 scripts/build-wheels.py <version> <assets dir> <out dir>

The wheels hold only the binary (installed into the environment's scripts folder) and metadata,
like ruff and uv do. Linux binaries are static (musl), so one wheel serves glibc and musl systems.
"""

import base64
import hashlib
import io
import sys
import tarfile
import zipfile
from pathlib import Path

TARGETS = {
    "x86_64-unknown-linux-musl": ("manylinux_2_17_x86_64.manylinux2014_x86_64.musllinux_1_1_x86_64", "lexiploy"),
    "aarch64-unknown-linux-musl": ("manylinux_2_17_aarch64.manylinux2014_aarch64.musllinux_1_1_aarch64", "lexiploy"),
    "x86_64-apple-darwin": ("macosx_10_12_x86_64", "lexiploy"),
    "aarch64-apple-darwin": ("macosx_11_0_arm64", "lexiploy"),
    "x86_64-pc-windows-msvc": ("win_amd64", "lexiploy.exe"),
}

# Fixed timestamp so the same inputs give the same wheel.
EPOCH = (2020, 1, 1, 0, 0, 0)


def record_hash(data: bytes) -> str:
    digest = base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b"=").decode()
    return f"sha256={digest}"


def read_binary(assets: Path, target: str, name: str) -> bytes:
    if target.endswith("windows-msvc"):
        with zipfile.ZipFile(assets / f"lexiploy-{target}.zip") as archive:
            return archive.read(name)
    with tarfile.open(assets / f"lexiploy-{target}.tar.gz") as archive:
        member = archive.extractfile(name)
        if member is None:
            raise SystemExit(f"{name} missing in lexiploy-{target}.tar.gz")
        return member.read()


def metadata(version: str, readme: str) -> str:
    return "\n".join(
        [
            "Metadata-Version: 2.1",
            "Name: lexiploy",
            f"Version: {version}",
            "Summary: Lexiploy CLI: push, publish and pull i18next translations",
            "Home-page: https://lexiploy.com",
            "License: MIT",
            "Project-URL: Source, https://github.com/lexiploy-dev/cli",
            "Project-URL: Issues, https://github.com/lexiploy-dev/cli/issues",
            "Keywords: i18n,i18next,translation,localization,cli,gettext",
            "Classifier: Environment :: Console",
            "Classifier: License :: OSI Approved :: MIT License",
            "Classifier: Programming Language :: Rust",
            "Classifier: Topic :: Software Development :: Internationalization",
            "Classifier: Topic :: Software Development :: Localization",
            "Requires-Python: >=3.8",
            "Description-Content-Type: text/markdown",
            "",
            readme,
        ]
    )


def build(version: str, target: str, tag: str, name: str, binary: bytes, readme: str, license_text: str, out: Path) -> Path:
    dist_info = f"lexiploy-{version}.dist-info"
    files = {
        f"lexiploy-{version}.data/scripts/{name}": (binary, 0o755),
        f"{dist_info}/METADATA": (metadata(version, readme).encode(), 0o644),
        f"{dist_info}/WHEEL": (
            f"Wheel-Version: 1.0\nGenerator: lexiploy build-wheels\nRoot-Is-Purelib: false\n"
            + "".join(f"Tag: py3-none-{t}\n" for t in tag.split("."))
        ).encode(),
        f"{dist_info}/licenses/LICENSE": (license_text.encode(), 0o644),
    }
    files = {path: (value if isinstance(value, tuple) else (value, 0o644)) for path, value in files.items()}
    record = "".join(f"{path},{record_hash(data)},{len(data)}\n" for path, (data, _) in files.items())
    record += f"{dist_info}/RECORD,,\n"
    files[f"{dist_info}/RECORD"] = (record.encode(), 0o644)

    wheel = out / f"lexiploy-{version}-py3-none-{tag}.whl"
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as archive:
        for path, (data, mode) in files.items():
            info = zipfile.ZipInfo(path, date_time=EPOCH)
            info.external_attr = (0o100000 | mode) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, data)
    wheel.write_bytes(buffer.getvalue())
    return wheel


def main() -> None:
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    version, assets, out = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
    root = Path(__file__).resolve().parent.parent
    readme = (root / "README.md").read_text(encoding="utf-8")
    license_text = (root / "LICENSE").read_text(encoding="utf-8")
    out.mkdir(parents=True, exist_ok=True)
    for target, (tag, name) in TARGETS.items():
        wheel = build(version, target, tag, name, read_binary(assets, target, name), readme, license_text, out)
        print(wheel)


if __name__ == "__main__":
    main()
