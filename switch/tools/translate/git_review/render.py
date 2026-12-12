"""按依赖顺序内联页面资源，生成可离线读取的单文件审校页。"""
import html
import json
import os
from pathlib import Path
import re

ASSETS = Path(__file__).with_name("assets")
STYLES = ("review.css", "edition.css", "workbench.css")
SCRIPTS = ("library.js", "notebook.js", "workbench.js", "inspector.js", "quality.js", "review.js")


def _bundle(folder, names):
    return "\n".join((ASSETS / folder / name).read_text(encoding="utf-8") for name in names)


def _initial_tabs(scenes):
    parts = []
    for index, scene in enumerate(scenes):
        selected = index == 0
        h_badge = (
            f'<span class="h-badge" title="H 文本 {scene["hLines"]} 行">H {scene["hLines"]}</span>'
            if scene["hLines"] else ""
        )
        parts.append(
            f'<button type="button" role="tab" id="tab-{html.escape(scene["id"])}" '
            f'data-scene="{html.escape(scene["id"])}" aria-selected="{str(selected).lower()}" '
            f'tabindex="{0 if selected else -1}">'
            f'<span class="tab-name">{html.escape(scene["id"])}{h_badge}</span>'
            f'<span class="tab-status">0/{scene["changeCount"]}</span></button>'
        )
    return "\n".join(parts)


def render_html(public, output_path):
    template = (ASSETS / "review.html").read_text(encoding="utf-8")
    css = _bundle("css", STYLES)
    js = _bundle("js", SCRIPTS)
    data = json.dumps(public, ensure_ascii=False, separators=(",", ":"))
    data = data.replace("&", "\\u0026").replace("<", "\\u003c").replace(">", "\\u003e")
    data = data.replace("\u2028", "\\u2028").replace("\u2029", "\\u2029")
    first_id = public["scenes"][0]["id"] if public["scenes"] else ""
    replacements = {
        "{{TITLE}}": html.escape(public["title"]),
        "{{CSS}}": css,
        "{{JS}}": js,
        "{{DATA}}": data,
        "{{TABS}}": _initial_tabs(public["scenes"]),
        "{{FIRST_SCENE_ID}}": f"tab-{html.escape(first_id)}",
        "{{BASE}}": html.escape(public["base"]),
        "{{BASE_COMMIT}}": html.escape(public["baseCommit"][:12]),
        "{{SCENE_COUNT}}": str(len(public["scenes"])),
        "{{CHANGE_COUNT}}": str(sum(s["changeCount"] for s in public["scenes"])),
    }
    template = re.sub(r"{{[A-Z_]+}}", lambda m: replacements[m.group()], template)
    output_path = Path(output_path)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    temporary = output_path.with_suffix(output_path.suffix + ".tmp")
    temporary.write_text(template, encoding="utf-8")
    os.replace(temporary, output_path)
    return output_path
