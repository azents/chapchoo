#!/usr/bin/env python3
"""Project selected Chapchoo tokens and artwork into native iOS build inputs."""

import json
import re
import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
GENERATED = ROOT / "swift/apps/chapchoo-ios/Generated"
CATALOG = GENERATED / "ChapchooAssets.xcassets"
ASSETS = ROOT / "typescript/packages/ui/assets"


def design_tokens():
    text = (ROOT / "DESIGN.md").read_text(encoding="utf-8")
    _, marker, tokens = text.partition("### Canonical design tokens")
    if not marker:
        raise ValueError("Canonical design tokens section is missing")
    match = re.search(r"```yaml\s*\n(.*?)\n```", tokens, re.DOTALL)
    if match is None:
        raise ValueError("Canonical design token payload is missing")
    return json.loads(match[1])


def catalog_entry(path, contents):
    path.mkdir(parents=True, exist_ok=True)
    data = {**contents, "info": {"author": "xcode", "version": 1}}
    (path / "Contents.json").write_text(
        json.dumps(data, indent=2) + "\n", encoding="utf-8"
    )


def color_entry(value):
    if not re.fullmatch(r"#[a-fA-F0-9]{6}", value):
        raise ValueError(f"Expected an sRGB hex color, got {value!r}")
    components = {
        name: f"{int(value[index : index + 2], 16) / 255:.6f}"
        for name, index in zip(("red", "green", "blue"), (1, 3, 5), strict=True)
    }
    components["alpha"] = "1.000000"
    return {
        "idiom": "universal",
        "color": {"color-space": "srgb", "components": components},
    }


def points(value):
    if not re.fullmatch(r"[0-9]+px", value):
        raise ValueError(f"Expected an integer layout token, got {value!r}")
    return int(value.removesuffix("px"))


def main():
    tokens = design_tokens()
    catalog_entry(CATALOG, {})
    roles = (
        "canvas",
        "ink",
        "accent",
        "accentText",
        "surfaceWarm",
        "selected",
        "secondary",
        "border",
        "navigation",
        "surface",
        "overlay",
        "onAccent",
        "accentSoft",
        "borderStrong",
        "muted",
        "success",
        "warning",
        "warningSoft",
        "danger",
        "dangerSoft",
    )
    for role in roles:
        light = color_entry(tokens["colors"][role])
        dark = color_entry(tokens["darkColors"][role])
        dark["appearances"] = [{"appearance": "luminosity", "value": "dark"}]
        catalog_entry(
            CATALOG / f"Chapchoo{role[0].upper()}{role[1:]}.colorset",
            {"colors": [light, dark]},
        )

    profile_colors = json.loads((ASSETS.parent / "src/profileColors.json").read_text())
    for key, colors in profile_colors["light"].items():
        for role, value in colors.items():
            dark = color_entry(profile_colors["dark"][key][role])
            dark["appearances"] = [{"appearance": "luminosity", "value": "dark"}]
            catalog_entry(
                CATALOG / f"AgentPalette-{key}-{role}.colorset",
                {"colors": [color_entry(value), dark]},
            )

    app_icon = CATALOG / "AppIcon.appiconset"
    catalog_entry(
        app_icon,
        {
            "images": [
                {
                    "filename": "Icon.png",
                    "idiom": "universal",
                    "platform": "ios",
                    "size": "1024x1024",
                }
            ]
        },
    )
    shutil.copyfile(ASSETS / "icons/01-retriever/icon-1024.png", app_icon / "Icon.png")

    codex = ASSETS / "icons/codex"
    codex_image = CATALOG / "CodexMark.imageset"
    catalog_entry(
        codex_image,
        {
            "images": [{"filename": "logo.svg", "idiom": "universal"}],
            "properties": {"preserves-vector-representation": True},
        },
    )
    shutil.copyfile(codex / "logo.svg", codex_image / "logo.svg")
    shutil.copyfile(codex / "LICENSE", GENERATED / "CodexArtworkLicense.txt")

    for source in sorted((ASSETS / "mascots/transparent").glob("*.png")):
        mascot = CATALOG / f"Agent-{source.stem}.imageset"
        catalog_entry(
            mascot, {"images": [{"filename": source.name, "idiom": "universal"}]}
        )
        shutil.copyfile(source, mascot / source.name)

    (GENERATED / "ChapchooMetrics.swift").write_text(
        "// Generated from DESIGN.md.\n"
        "import CoreGraphics\n\n"
        "enum ChapchooMetrics {\n"
        f"  static let smallSpacing: CGFloat = {points(tokens['spacing']['sm'])}\n"
        f"  static let mediumSpacing: CGFloat = {points(tokens['spacing']['md'])}\n"
        f"  static let largeSpacing: CGFloat = {points(tokens['spacing']['lg'])}\n"
        f"  static let extraLargeSpacing: CGFloat = {points(tokens['spacing']['xl'])}\n"
        f"  static let controlRadius: CGFloat = {points(tokens['rounded']['control'])}\n"
        f"  static let surfaceRadius: CGFloat = {points(tokens['rounded']['surface'])}\n"
        f"  static let touchTarget: CGFloat = {tokens['layout']['touchTarget']}\n"
        f"  static let readingMeasure: CGFloat = {tokens['layout']['readingMeasure']}\n"
        "}\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()
