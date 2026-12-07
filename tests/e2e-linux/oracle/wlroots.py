from __future__ import annotations

import json

from oracle.gsettings import tool
from runner.session import Tier


def _control(tier: Tier) -> str:
    found = sorted(tier.runtime_dir.glob("sway-ipc.*"))
    if len(found) != 1:
        raise RuntimeError(f"expected one compositor control socket in {tier.runtime_dir}: {found}")
    return str(found[0])


def command(tier: Tier, text: str) -> None:
    tool(tier, ["swaymsg", "-s", _control(tier), "--", *text.split()])


def outputs(tier: Tier) -> list[dict]:
    raw = tool(tier, ["swaymsg", "-s", _control(tier), "-t", "get_outputs", "-r"])
    rows = []
    for item in json.loads(raw):
        rect = item["rect"]
        rows.append({
            "name": item["name"],
            "x": rect["x"],
            "y": rect["y"],
            "width": rect["width"],
            "height": rect["height"],
            "scale": item["scale"],
            "transform": item["transform"],
        })
    return sorted(rows, key=lambda row: row["name"])


def focused_window(tier: Tier) -> dict:
    """The focused toplevel's content origin on the layout and its app id."""
    raw = tool(tier, ["swaymsg", "-s", _control(tier), "-t", "get_tree", "-r"])
    found: list[dict] = []

    def walk(node: dict) -> None:
        if node.get("focused") and node.get("pid"):
            found.append(node)
        for child in node.get("nodes", []) + node.get("floating_nodes", []):
            walk(child)

    walk(json.loads(raw))
    if len(found) != 1:
        raise RuntimeError(f"expected one focused toplevel, found {len(found)}")
    node = found[0]
    inner = node["window_rect"]
    return {
        "x": node["rect"]["x"] + inner["x"],
        "y": node["rect"]["y"] + inner["y"],
        "pid": node["pid"],
    }
