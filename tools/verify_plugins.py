#!/usr/bin/env python3
"""校验 Feather 插件清单。

用法：
    python tools/verify_plugins.py [插件目录 ...]

默认检查仓库内的 plugins/。对每个插件输出：
- 清单来源（头部注释 / plugin.json）
- id、版本、最低 API、语言作用域、菜单去处
- 错误：缺 id、API 过高、未知 grant、未知事件、重复 id

退出码：0 全部通过；1 存在错误。
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

API_VERSION = (1, 2, 0)

KNOWN_GRANTS = {
    "editor.read",
    "editor.write",
    "editor.decorate",
    "ui.notify",
    "ui.status",
}

KNOWN_EVENTS = {
    "open",
    "close",
    "beforeSave",
    "afterSave",
    "change",
    "cursorMove",
    "command",
    "start",
    "exit",
}

KNOWN_MENU = {"main", "settings", "palette", "hidden"}

HEADER_START = "// ==FeatherPlugin=="
HEADER_END = "// ==/FeatherPlugin=="


def version_tuple(text: str) -> tuple[int, int, int]:
    parts = []
    for chunk in text.strip().split(".")[:3]:
        digits = "".join(ch for ch in chunk if ch.isdigit())
        parts.append(int(digits) if digits else 0)
    while len(parts) < 3:
        parts.append(0)
    return tuple(parts)  # type: ignore[return-value]


def parse_header(text: str) -> dict[str, str]:
    header: dict[str, str] = {}
    inside = False
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith(HEADER_START):
            inside = True
            continue
        if stripped.startswith(HEADER_END):
            break
        if not inside:
            continue
        body = stripped.lstrip("/").strip()
        if not body.startswith("@"):
            continue
        key, _, value = body[1:].partition(" ")
        header[key.strip().lower()] = value.strip()
    return header


def load_manifest(path: Path) -> tuple[dict, list[str]]:
    errors: list[str] = []
    manifest: dict = {}
    script: Path | None = None
    if path.is_dir():
        plugin_json = path / "plugin.json"
        if plugin_json.is_file():
            try:
                raw = json.loads(plugin_json.read_text(encoding="utf-8"))
            except json.JSONDecodeError as exc:
                return {}, [f"plugin.json 解析失败: {exc}"]
            main = raw.get("main", "main.js")
            script = path / main
            manifest.update({k: v for k, v in raw.items() if k != "main"})
        if script is None:
            candidates = sorted(path.glob("*.js"))
            if not candidates:
                return {}, ["目录中没有 .js 或 plugin.json"]
            script = candidates[0]
    else:
        script = path

    try:
        text = script.read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        return {}, [f"读取脚本失败: {exc}"]

    header = parse_header(text)
    for key in ("id", "name", "version", "api", "priority", "when", "menu", "keybinding"):
        if key in header and key not in manifest:
            manifest[key] = header[key]
    if "events" in header:
        manifest.setdefault("events", header["events"].split())
    if "grant" in header:
        manifest.setdefault("grant", header["grant"].split())
    manifest["_script"] = str(script)
    return manifest, errors


def check_manifest(manifest: dict) -> list[str]:
    errors: list[str] = []
    if not manifest.get("id"):
        errors.append("缺少 @id")
    api = manifest.get("api")
    if api and version_tuple(str(api)) > API_VERSION:
        errors.append(f"要求 API {api}，当前仅支持 {'.'.join(map(str, API_VERSION))}")
    for grant in manifest.get("grant", []) or []:
        if grant not in KNOWN_GRANTS:
            errors.append(f"未知 grant: {grant}")
    events = manifest.get("events", []) or []
    for event in events:
        name = str(event).split(":")[0]
        if name not in KNOWN_EVENTS:
            errors.append(f"未知事件: {name}")
    menu = manifest.get("menu")
    if menu and str(menu).lower() not in KNOWN_MENU:
        errors.append(f"未知 menu: {menu}")
    priority = manifest.get("priority")
    if priority is not None:
        try:
            int(priority)
        except (TypeError, ValueError):
            errors.append(f"priority 不是整数: {priority}")
    return errors


def main(argv: list[str]) -> int:
    roots = [Path(p) for p in argv[1:]] or [Path("plugins")]
    entries: list[Path] = []
    for root in roots:
        if root.is_dir():
            # 显式传入带 plugin.json 的目录时，把它当作单个插件；
            # 否则视为插件容器的根目录，扫描其子项。
            if (root / "plugin.json").is_file():
                entries.append(root)
                continue
            for child in sorted(root.iterdir()):
                if child.name.startswith(("_", ".")):
                    continue
                if child.is_dir() or child.suffix == ".js":
                    entries.append(child)
        elif root.is_file():
            entries.append(root)

    if not entries:
        print("没有找到插件")
        return 1

    seen: dict[str, str] = {}
    failed = 0
    for entry in entries:
        manifest, errors = load_manifest(entry)
        errors += check_manifest(manifest)
        plugin_id = str(manifest.get("id") or entry.name)
        if plugin_id in seen:
            errors.append(f"重复 id，已存在于 {seen[plugin_id]}")
        else:
            seen[plugin_id] = str(entry)
        status = "OK" if not errors else "FAIL"
        if errors:
            failed += 1
        print(f"[{status}] {plugin_id}  ({entry})")
        print(
            "       version={version} api={api} when={when} menu={menu}".format(
                version=manifest.get("version", "0.0.0"),
                api=manifest.get("api", "-"),
                when=",".join(manifest.get("when", []) or []) or "*",
                menu=manifest.get("menu", "main"),
            )
        )
        for err in errors:
            print(f"       - {err}")

    print(f"\n共 {len(entries)} 个插件，{failed} 个有问题")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
