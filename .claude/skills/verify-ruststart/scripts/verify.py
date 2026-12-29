#!/usr/bin/env python3
import argparse
import json
import os
import pathlib
import subprocess
import tempfile


def run(cmd, env=None):
    res = subprocess.run(cmd, capture_output=True, text=True, env=env)
    if res.returncode != 0:
        raise SystemExit(
            f"Command failed ({res.returncode}): {cmd}\nSTDOUT:\n{res.stdout}\nSTDERR:\n{res.stderr}"
        )
    return res.stdout.strip()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", required=True)
    args = ap.parse_args()
    bin_path = args.bin

    ver = run([bin_path, "--version"])
    assert ver.startswith("ruststart "), f"unexpected --version: {ver}"

    doc = run([bin_path, "--doctor"])
    assert "ok version=" in doc and "hook_free=true" in doc and "explorer_injection=false" in doc, doc

    st = run([bin_path, "--self-test"])
    assert "self-test ok" in st, st

    with tempfile.TemporaryDirectory() as tmp:
        cache = [
            {
                "id": "lnk:rustdictate",
                "name": "RustDictate",
                "subtitle": "Rust Tools",
                "launch": {"Shortcut": "C:\\rustdictate.exe"},
                "source": "RustTools",
            },
            {
                "id": "aumid:terminal",
                "name": "Windows Terminal",
                "subtitle": "App",
                "launch": {"AppModelId": "Microsoft.WindowsTerminal"},
                "source": "AppsFolder",
            },
        ]
        pathlib.Path(tmp, "apps-cache.json").write_text(json.dumps(cache))
        pathlib.Path(tmp, "state.json").write_text(
            json.dumps({"pinned": ["lnk:rustdictate"], "usage": {}, "position": "left", "hotkey": "alt+space"})
        )
        env = dict(os.environ, RUSTSTART_DIR=tmp)
        out_empty = run([bin_path, "--search", ""], env=env)
        assert out_empty.splitlines()[0].startswith("RustDictate |"), f"pinned not first:\n{out_empty}"

        out_wt = run([bin_path, "--search", "wt"], env=env)
        assert out_wt.splitlines()[0].startswith("Windows Terminal |"), f"acronym failed:\n{out_wt}"

    # Static zero-hook and zero-timer footprint checks
    src_root = pathlib.Path(__file__).resolve().parents[4] / "src"
    for rs in src_root.rglob("*.rs"):
        txt = rs.read_text(encoding="utf-8", errors="ignore")
        assert "WH_KEYBOARD_LL" not in txt, f"Forbidden keyboard hook in {rs}"
        assert "SetTimer" not in txt, f"Forbidden polling timer in {rs}"

    print(f"VERIFY OK: {ver} | {doc} | {st}")


if __name__ == "__main__":
    main()
