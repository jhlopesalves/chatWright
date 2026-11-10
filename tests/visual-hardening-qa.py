"""Offline Chromium regression and screenshot matrix for the final visual hardening.

Start `pnpm dev`, then run:
    uv run --with playwright python tests/visual-hardening-qa.py
"""

import argparse
import json
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", default="http://127.0.0.1:1420")
    parser.add_argument("--output", type=Path, default=Path(".internal/test-results/visual-hardening"))
    parser.add_argument("--chromium", default="/usr/bin/google-chrome")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    results = []
    errors = []

    def screenshot(page, name):
        page.screenshot(path=str(args.output / f"{name}.png"), animations="disabled")

    def layout(page, width, height):
        assert page.evaluate("document.documentElement.scrollWidth") <= width
        for selector in [".dialog", ".dialog-body", ".select-listbox", ".conversation-menu"]:
            for node in page.locator(selector).all():
                if not node.is_visible():
                    continue
                bounds = node.bounding_box()
                assert bounds["x"] >= -1 and bounds["x"] + bounds["width"] <= width + 1, (
                    selector,
                    bounds,
                )
                assert bounds["y"] >= -1 and bounds["y"] + bounds["height"] <= height + 1, (
                    selector,
                    bounds,
                )
                assert node.evaluate("el => el.scrollWidth <= el.clientWidth + 1"), selector

    with sync_playwright() as p:
        browser = p.chromium.launch(
            executable_path=args.chromium, headless=True, args=["--no-sandbox"]
        )
        for theme in ["light", "dark"]:
            for width, height in [
                (1920, 1080),
                (1366, 768),
                (900, 900),
                (700, 844),
                (390, 844),
                (320, 640),
            ]:
                print(f"{theme}: {width}x{height}", flush=True)
                context = browser.new_context(
                    viewport={"width": width, "height": height},
                    timezone_id="America/Sao_Paulo",
                    has_touch=width <= 700,
                    is_mobile=width <= 700,
                )
                page = context.new_page()
                page.on("pageerror", lambda error: errors.append(str(error)))
                page.goto(
                    f"{args.base_url}/tests/qa.html?count=2&navigation=personal&theme={theme}"
                )
                page.get_by_role("textbox", name="Message", exact=True).wait_for()
                page.evaluate("document.fonts.ready")
                prefix = f"{theme}-{width}x{height}"
                opener = page.get_by_role("button", name="Toggle navigation", exact=True)
                if width > 700:
                    expect(opener).to_have_count(0)
                    collapse = page.get_by_role("button", name="Collapse sidebar", exact=True)
                    expect(collapse).to_be_visible()
                    screenshot(page, f"{prefix}-sidebar-open")
                    collapse.click()
                    expect(opener).to_be_visible()
                    expect(opener).to_be_focused()
                    expect(page.locator(".navigation")).not_to_be_visible()
                    screenshot(page, f"{prefix}-sidebar-collapsed")
                    page.keyboard.press("Control+b")
                    expect(opener).to_have_count(0)
                    expect(collapse).to_be_focused()
                else:
                    expect(opener).to_have_attribute("aria-expanded", "false")
                    opener.click()
                    expect(page.locator(".chat-area")).to_have_attribute("inert", "")
                    expect(
                        page.locator('.chat-area [aria-controls="navigation-sidebar"]')
                    ).to_have_attribute("aria-expanded", "true")
                    expect(page.get_by_role("button", name="Collapse sidebar")).to_have_count(0)
                    screenshot(page, f"{prefix}-drawer-open")
                add = page.get_by_role("button", name="Add", exact=True)
                add.focus()
                page.keyboard.press("Enter")
                expect(page.get_by_role("menuitem", name="New assistant")).to_be_focused()
                expect(page.get_by_role("menuitem")).to_have_count(2)
                expect(
                    page.get_by_role("button", name="New assistant", exact=True)
                ).to_have_count(0)
                expect(page.get_by_role("button", name="New folder", exact=True)).to_have_count(0)
                page.keyboard.press("End")
                expect(page.get_by_role("menuitem", name="New folder")).to_be_focused()
                page.keyboard.press("Home")
                page.keyboard.press("ArrowDown")
                expect(page.get_by_role("menuitem", name="New folder")).to_be_focused()
                layout(page, width, height)
                screenshot(page, f"{prefix}-add-menu")
                page.keyboard.press("Escape")
                expect(add).to_be_focused()
                expect(page.get_by_role("menu")).to_have_count(0)
                page.keyboard.press("ArrowDown")
                page.keyboard.press("Tab")
                expect(page.get_by_role("menu")).to_have_count(0)
                if width <= 700:
                    page.keyboard.press("Escape")
                    expect(opener).to_be_focused()
                    opener.click()
                page.get_by_role("button", name="Settings", exact=True).click()
                dialog = page.get_by_role("dialog", name="Settings", exact=True)
                expect(dialog).to_be_focused()
                expect(dialog.locator("footer")).to_have_count(0)
                modal_width = dialog.bounding_box()["width"]
                assert 760 <= modal_width <= 800 if width >= 800 else modal_width <= width - 16
                layout(page, width, height)
                screenshot(page, f"{prefix}-appearance")
                theme_select = page.get_by_role("combobox", name="Theme", exact=True)
                theme_select.focus()
                page.keyboard.press("Enter")
                expect(page.get_by_role("listbox", name="Theme")).to_be_visible()
                assert page.locator(".select-listbox").evaluate(
                    'el => el.parentElement.classList.contains("dialog")'
                )
                for key in ["ArrowDown", "ArrowUp", "Home", "End"]:
                    page.keyboard.press(key)
                    active = theme_select.get_attribute("aria-activedescendant")
                    option = page.locator(f'[id="{active}"]')
                    bounds = option.bounding_box()
                    assert bounds["y"] >= 0 and bounds["y"] + bounds["height"] <= height
                layout(page, width, height)
                screenshot(page, f"{prefix}-theme-select")
                page.keyboard.press("Escape")
                expect(theme_select).to_be_focused()
                expect(dialog).to_be_visible()
                theme_select.click()
                page.get_by_role("heading", name="Appearance", exact=True).click()
                expect(page.get_by_role("listbox")).to_have_count(0)
                expect(theme_select).to_be_focused()
                # Keyboard selection applies immediately without creating a saved-settings footer.
                page.keyboard.press("Enter")
                page.keyboard.press("Home" if theme == "light" else "End")
                if theme == "light":
                    page.keyboard.press("ArrowDown")
                page.keyboard.press("Space")
                expect(page.locator("html")).to_have_attribute("data-theme", theme)
                expect(dialog.locator("footer")).to_have_count(0)

                page.get_by_role("button", name="Providers", exact=True).click()
                expect(dialog.locator("footer")).to_have_count(0)
                expect(page.get_by_role("region", name="OpenRouter settings")).to_be_visible()
                expect(page.get_by_role("region", name="OpenAI Direct settings")).to_be_visible()
                for status in page.locator(".provider-block .settings-intro p").all():
                    assert (
                        "cached" not in status.inner_text()
                        and "fetched" not in status.inner_text()
                    )
                    assert "Fetched " in status.get_attribute("title")
                provider_geometry = dialog.locator(".dialog-body").evaluate(
                    "el => ({height:el.clientHeight, content:el.scrollHeight})"
                )
                if height >= 1000:
                    assert provider_geometry["content"] <= provider_geometry["height"] + 1, (
                        provider_geometry
                    )
                layout(page, width, height)
                screenshot(page, f"{prefix}-providers")

                page.get_by_role("button", name="Web", exact=True).click()
                expect(dialog.locator("footer")).to_have_count(0)
                advanced = page.get_by_role("button", name="Advanced", exact=True)
                expect(advanced).to_have_attribute("aria-expanded", "false")
                expect(page.get_by_role("region", name="Advanced Web settings")).to_have_count(0)
                screenshot(page, f"{prefix}-web-closed")
                advanced.focus()
                page.keyboard.press("Enter")
                expect(page.get_by_role("region", name="Advanced Web settings")).to_be_visible()
                layout(page, width, height)
                screenshot(page, f"{prefix}-web-open")
                limit = page.get_by_role("combobox", name="Maximum web tool calls per response")
                limit.focus()
                page.keyboard.press("Enter")
                layout(page, width, height)
                screenshot(page, f"{prefix}-limit-select")
                page.keyboard.press("End")
                page.keyboard.press("Enter")
                expect(dialog.locator("footer")).to_be_visible()
                expect(
                    page.get_by_role("button", name="Save changes", exact=True)
                ).to_be_visible()
                assert dialog.bounding_box()["width"] == modal_width
                layout(page, width, height)
                screenshot(page, f"{prefix}-dirty-footer")
                page.get_by_role("button", name="Cancel", exact=True).click()
                expect(page.get_by_role("button", name="Keep editing")).to_be_focused()
                page.get_by_role("button", name="Keep editing").click()
                expect(limit).to_contain_text("5")
                page.get_by_role("button", name="Cancel", exact=True).click()
                page.get_by_role("button", name="Discard changes", exact=True).click()
                expect(dialog).to_have_count(0)
                if width <= 700:
                    page.locator(".navigation").get_by_role(
                        "button", name="Close navigation"
                    ).click()
                # Pending workspaces stay current and usable without leaking into navigation.
                if width <= 700:
                    opener.click()
                page.get_by_role("button", name="New conversation with Personal").click()
                expect(page.locator(".chat-heading")).to_contain_text("Unsaved")
                expect(
                    page.locator('.navigation [data-conversation-id^="pending:"]')
                ).to_have_count(0)
                page.get_by_role("textbox", name="Message", exact=True).fill("A pending draft")
                expect(page.get_by_role("button", name="Send", exact=True)).to_be_enabled()
                screenshot(page, f"{prefix}-pending-workspace")
                results.append(
                    {
                        "theme": theme,
                        "width": width,
                        "height": height,
                        "provider_body": provider_geometry,
                        "status": "passed",
                    }
                )
                context.close()

            # Match the native Android landscape viewport after the IME opens.
            # This is a CSS geometry regression, not evidence of native IME behaviour.
            context = browser.new_context(
                viewport={"width": 754, "height": 344}, has_touch=True, is_mobile=True
            )
            page = context.new_page()
            page.on("pageerror", lambda error: errors.append(str(error)))
            page.goto(f"{args.base_url}/tests/qa.html?count=2&theme={theme}")
            composer = page.get_by_role("textbox", name="Message", exact=True)
            composer.fill("A landscape draft")
            for height in [155, 344, 155, 344]:
                page.set_viewport_size({"width": 754, "height": height})
                bounds = page.get_by_role("button", name="Send", exact=True).bounding_box()
                assert bounds["y"] >= 0 and bounds["y"] + bounds["height"] <= height, bounds
                expect(composer).to_be_focused()
            page.set_viewport_size({"width": 754, "height": 155})
            screenshot(page, f"{theme}-landscape-keyboard-height")
            context.close()

            # Both populated sections retain exactly one contextual creation control.
            context = browser.new_context(viewport={"width": 1440, "height": 1080})
            page = context.new_page()
            page.on("pageerror", lambda error: errors.append(str(error)))
            page.goto(f"{args.base_url}/tests/qa.html?count=2&navigation=populated&theme={theme}")
            page.get_by_role("textbox", name="Message", exact=True).wait_for()
            expect(page.get_by_role("button", name="Add", exact=True)).to_have_count(0)
            expect(page.get_by_role("button", name="New assistant", exact=True)).to_have_count(1)
            expect(page.get_by_role("button", name="New folder", exact=True)).to_have_count(1)
            screenshot(page, f"{theme}-populated-sidebar")
            context.close()
        assert not errors, errors
        browser.close()
    (args.output / "results.json").write_text(
        json.dumps({"matrix": results, "browser_errors": errors}, indent=2) + "\n"
    )
    print(
        f"Passed {len(results)} light/dark viewport cases plus populated navigation; no browser errors."
    )


if __name__ == "__main__":
    main()
