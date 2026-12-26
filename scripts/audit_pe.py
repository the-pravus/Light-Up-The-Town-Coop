#!/usr/bin/env python3
"""Standalone pure-Python Win64 PE export & import auditor for `winhttp.dll`."""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import struct
import sys
from typing import Any

SYSTEM32_WINHTTP = (
    pathlib.Path(os.environ.get("SystemRoot", r"C:\Windows"))
    / "System32"
    / "winhttp.dll"
)

BASE_FORBIDDEN_DLLS = {
    "steam_api64.dll",
    "gameoverlayrenderer64.dll",
}

FORBIDDEN_IMPORTS = {
    "SetForegroundWindow",
    "AllowSetForegroundWindow",
    "BringWindowToTop",
    "SetWindowsHookExA",
    "SetWindowsHookExW",
    "GetAsyncKeyState",
    "WriteProcessMemory",
    "CreateRemoteThread",
    "SetProcessInformation",
}

EDITION_RULES = {
    "solo": {
        "max_bytes": 18 * 1024 * 1024,
        "marker_prefix": b"LUTT_MOD_EDITION=community_patch:",
        "extra_forbidden_dlls": {"ws2_32.dll"},
    },
    "coop": {
        "max_bytes": 24 * 1024 * 1024,
        "marker_prefix": b"LUTT_MOD_EDITION=coop:",
        "extra_forbidden_dlls": set(),
    },
}


class PeImage:
    def __init__(self, path: pathlib.Path) -> None:
        self.path = pathlib.Path(path)
        self.data = self.path.read_bytes()
        if len(self.data) < 0x100 or self.data[:2] != b"MZ":
            raise ValueError(f"Not a valid PE file: {self.path}")
        pe_off = struct.unpack_from("<I", self.data, 0x3C)[0]
        if self.data[pe_off : pe_off + 4] != b"PE\x00\x00":
            raise ValueError(f"Missing PE signature: {self.path}")
        self.num_sections = struct.unpack_from("<H", self.data, pe_off + 6)[0]
        opt_size = struct.unpack_from("<H", self.data, pe_off + 20)[0]
        opt_off = pe_off + 24
        magic = struct.unpack_from("<H", self.data, opt_off)[0]
        if magic != 0x20B:
            raise ValueError(f"Expected PE32+ (Win64), got magic {magic:#x}")
        self.dd_off = opt_off + 112
        sec_off = opt_off + opt_size
        self.sections: list[tuple[int, int, int]] = []
        for i in range(self.num_sections):
            s = sec_off + i * 40
            vsize, va, rsize, roff = struct.unpack_from("<IIII", self.data, s + 8)
            self.sections.append((va, max(vsize, rsize), roff))

    def data_dir(self, index: int) -> tuple[int, int]:
        return struct.unpack_from("<II", self.data, self.dd_off + index * 8)

    def rva_to_off(self, rva: int) -> int:
        for va, sz, roff in self.sections:
            if va <= rva < va + sz:
                return roff + (rva - va)
        raise ValueError(f"RVA {rva:#x} outside sections in {self.path}")

    def read_cstr(self, rva: int) -> str:
        off = self.rva_to_off(rva)
        end = self.data.index(b"\x00", off)
        return self.data[off:end].decode("ascii", errors="replace")

    def exports(self) -> dict[str, Any]:
        exp_rva, exp_size = self.data_dir(0)
        if exp_rva == 0:
            return {"count": 0, "named": 0, "unnamed": 0, "entries": []}
        eoff = self.rva_to_off(exp_rva)
        (
            _chars,
            _ts,
            _maj,
            _min,
            _name_rva,
            base,
            num_funcs,
            num_names,
            funcs_rva,
            names_rva,
            ords_rva,
        ) = struct.unpack_from("<IIHHIIIIIII", self.data, eoff)
        idx_to_name: dict[int, str] = {}
        for i in range(num_names):
            nrva = struct.unpack_from("<I", self.data, self.rva_to_off(names_rva + i * 4))[0]
            ord_idx = struct.unpack_from("<H", self.data, self.rva_to_off(ords_rva + i * 2))[0]
            idx_to_name[ord_idx] = self.read_cstr(nrva)
        entries = []
        unnamed = 0
        for i in range(num_funcs):
            frva = struct.unpack_from("<I", self.data, self.rva_to_off(funcs_rva + i * 4))[0]
            if frva == 0:
                continue
            name = idx_to_name.get(i)
            if name is None:
                unnamed += 1
            entries.append({"ordinal": base + i, "name": name, "rva": frva})
        return {
            "count": len(entries),
            "named": len(entries) - unnamed,
            "unnamed": unnamed,
            "entries": entries,
        }

    def imports(self) -> dict[str, list[str]]:
        result: dict[str, list[str]] = {}
        imp_rva, _ = self.data_dir(1)
        if imp_rva != 0:
            off = self.rva_to_off(imp_rva)
            while True:
                orig_first, _ts, _fwd, name_rva, first_thunk = struct.unpack_from(
                    "<IIIII", self.data, off
                )
                if orig_first == 0 and name_rva == 0 and first_thunk == 0:
                    break
                dll = self.read_cstr(name_rva).lower()
                thunk_rva = orig_first or first_thunk
                funcs: list[str] = []
                if thunk_rva:
                    toff = self.rva_to_off(thunk_rva)
                    while True:
                        val = struct.unpack_from("<Q", self.data, toff)[0]
                        if val == 0:
                            break
                        if val & (1 << 63):
                            funcs.append(f"#{val & 0xFFFF}")
                        else:
                            funcs.append(self.read_cstr(int(val & 0x7FFFFFFF) + 2))
                        toff += 8
                result.setdefault(dll, []).extend(funcs)
                off += 20

        # Also inspect delay-load import directory (index 13)
        delay_rva, _ = self.data_dir(13)
        if delay_rva != 0:
            off = self.rva_to_off(delay_rva)
            while True:
                _attrs, name_rva, _hmod, _iat, int_rva = struct.unpack_from(
                    "<IIIII", self.data, off
                )
                if name_rva == 0:
                    break
                dll = self.read_cstr(name_rva).lower()
                funcs = []
                if int_rva:
                    try:
                        toff = self.rva_to_off(int_rva)
                        while True:
                            val = struct.unpack_from("<Q", self.data, toff)[0]
                            if val == 0:
                                break
                            if val & (1 << 63):
                                funcs.append(f"#{val & 0xFFFF}")
                            else:
                                funcs.append(self.read_cstr(int(val & 0x7FFFFFFF) + 2))
                            toff += 8
                    except ValueError:
                        pass
                result.setdefault(f"delay:{dll}", []).extend(funcs)
                off += 32
        return result


_DEF_EXPORT_RE = re.compile(
    r"^\s*([A-Za-z_][A-Za-z0-9_]*)(?:\s*=\s*[A-Za-z_][A-Za-z0-9_]*)?\s+@(\d+)\b"
)


def find_default_def(edition: str) -> pathlib.Path | None:
    repo_root = pathlib.Path(__file__).resolve().parents[1]
    preferred = "lutt-coop-dll" if edition == "coop" else "lutt-patch-dll"
    for crate in (preferred, "lutt-coop-dll", "lutt-patch-dll"):
        cand = repo_root / "crates" / crate / "winhttp.def"
        if cand.is_file():
            return cand
    return None


def parse_def_exports(def_path: pathlib.Path) -> list[tuple[int, str]]:
    pairs: list[tuple[int, str]] = []
    in_exports = False
    for raw_line in def_path.read_text(encoding="utf-8").splitlines():
        line = raw_line.split(";", 1)[0].strip()
        if not line:
            continue
        if line.upper() == "EXPORTS":
            in_exports = True
            continue
        if not in_exports:
            continue
        match = _DEF_EXPORT_RE.match(line)
        if match:
            pairs.append((int(match.group(2)), match.group(1)))
    pairs.sort(key=lambda item: item[0])
    return pairs


def _extract_marker(data: bytes, prefix: bytes) -> str | None:
    idx = data.find(prefix)
    if idx < 0:
        return None
    end = idx
    limit = min(len(data), idx + 128)
    while end < limit and 0x20 < data[end] < 0x7F:
        end += 1
    return data[idx:end].decode("ascii", errors="replace")


def audit_winhttp_dll(
    dll_path: pathlib.Path,
    edition: str = "coop",
    sys32_path: pathlib.Path = SYSTEM32_WINHTTP,
    expected_version: str | None = None,
    def_path: pathlib.Path | None = None,
) -> dict[str, Any]:
    if edition not in EDITION_RULES:
        raise ValueError(f"Unsupported edition '{edition}'. Choose coop or solo.")
    rule = EDITION_RULES[edition]
    target = PeImage(dll_path)
    ref = PeImage(sys32_path)
    t_exp = target.exports()
    r_exp = ref.exports()
    imps = target.imports()

    sys32_pairs = [(e["ordinal"], e["name"]) for e in r_exp["entries"]]
    tgt_pairs = [(e["ordinal"], e["name"]) for e in t_exp["entries"]]
    sys32_names = {e["name"] for e in r_exp["entries"] if e["name"]}
    tgt_names = {e["name"] for e in t_exp["entries"] if e["name"]}

    # Windows Server 2025 / 24H2+ adds newer winhttp.dll exports beyond the
    # 70 exports in our .def file. Validate exact ordinals against winhttp.def
    # and ensure every exported name is a real System32 winhttp.dll export.
    resolved_def = def_path if def_path is not None else find_default_def(edition)
    if resolved_def is not None and resolved_def.is_file():
        expected_pairs = parse_def_exports(resolved_def)
    else:
        resolved_def = None
        expected_pairs = sys32_pairs

    expected_names = {name for _ord, name in expected_pairs if name}
    missing = sorted(expected_names - tgt_names)
    extra = sorted((tgt_names - expected_names) | (tgt_names - sys32_names))
    sys32_exact = (len(sys32_pairs) != len(expected_pairs)) or (sys32_pairs == tgt_pairs)
    ordinal_exact = (expected_pairs == tgt_pairs) and sys32_exact

    forbidden_dll_set = BASE_FORBIDDEN_DLLS | rule["extra_forbidden_dlls"]
    imported_dlls = {k.removeprefix("delay:") for k in imps}
    bad_dlls = sorted(imported_dlls & forbidden_dll_set)
    all_funcs = {fn for fns in imps.values() for fn in fns}
    bad_funcs = sorted(all_funcs & FORBIDDEN_IMPORTS)

    size_bytes = len(target.data)
    max_bytes = rule["max_bytes"]
    size_ok = size_bytes <= max_bytes

    marker_prefix = rule["marker_prefix"]
    if expected_version:
        required_marker = marker_prefix + expected_version.encode("ascii")
        marker_found = required_marker in target.data
    else:
        marker_found = marker_prefix in target.data
    detected_marker = _extract_marker(target.data, b"LUTT_MOD_EDITION=")

    ok = (
        t_exp["count"] == 70
        and t_exp["named"] == 70
        and t_exp["unnamed"] == 0
        and not missing
        and not extra
        and ordinal_exact
        and not bad_dlls
        and not bad_funcs
        and size_ok
        and marker_found
    )
    return {
        "ok": ok,
        "edition": edition,
        "dll_path": str(dll_path),
        "def_path": str(resolved_def) if resolved_def is not None else None,
        "sys32_export_count": r_exp["count"],
        "size_bytes": size_bytes,
        "max_bytes": max_bytes,
        "size_ok": size_ok,
        "marker_prefix": marker_prefix.decode("ascii"),
        "expected_version": expected_version,
        "marker_found": marker_found,
        "detected_marker": detected_marker,
        "export_count": t_exp["count"],
        "named_exports": t_exp["named"],
        "unnamed_exports": t_exp["unnamed"],
        "ordinal_exact_match": ordinal_exact,
        "missing_exports": missing,
        "extra_exports": extra,
        "imported_dlls": sorted(imps.keys()),
        "forbidden_dlls": bad_dlls,
        "forbidden_imports": bad_funcs,
        "forbidden_focus_imports": bad_funcs,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Audit Win64 winhttp.dll exports and imports.")
    parser.add_argument("--edition", choices=("coop", "solo"), default="coop")
    parser.add_argument("--dll", required=True, type=pathlib.Path)
    parser.add_argument("--sys32", type=pathlib.Path, default=SYSTEM32_WINHTTP)
    parser.add_argument("--def-file", type=pathlib.Path, default=None)
    parser.add_argument("--expected-version", default=None)
    args = parser.parse_args(argv)
    try:
        report = audit_winhttp_dll(
            args.dll,
            edition=args.edition,
            sys32_path=args.sys32,
            expected_version=args.expected_version,
            def_path=args.def_file,
        )
    except Exception as exc:
        print(json.dumps({"ok": False, "error": str(exc)}, indent=2))
        return 1
    print(json.dumps(report, indent=2))
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
