"""Offline Chromium checks against the separate Vite fixture, without native data.

Start `pnpm dev`, then run:
    uv run --with playwright python tests/ui-corrections-qa.py
"""

import argparse
import json
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", default="http://127.0.0.1:1420")
    parser.add_argument("--output", type=Path, default=Path(".internal/test-results/ui-corrections"))
    parser.add_argument("--chromium", default="/usr/bin/google-chrome")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    errors: list[str] = []
    results: list[dict] = []

    def load(browser, width, theme, *, extra="", touch=False):
        context = browser.new_context(
            viewport={"width": width, "height": 1000 if width > 700 else 844},
            timezone_id="America/Sao_Paulo",
            has_touch=touch,
            is_mobile=touch and width <= 700,
        )
        page = context.new_page()
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto(
            f"{args.base_url}/tests/qa.html?count=2&theme={theme}&navigation=history{extra}"
        )
        page.get_by_role("textbox", name="Message", exact=True).wait_for()
        page.evaluate("document.fonts.ready")
        page.evaluate("""document.fonts.load('italic 400 16px "Source Sans 3"')""")
        assert page.evaluate(
            """document.fonts.check('400 16px Manrope') &&
            document.fonts.check('italic 400 16px "Source Sans 3"')"""
        )
        expect(page.locator("vite-error-overlay")).to_have_count(0)
        return page

    def screenshot(page, name):
        page.screenshot(path=str(args.output / f"{name}.png"), animations="disabled")

    def check_layout(page, width):
        assert page.evaluate("document.documentElement.scrollWidth") <= width
        for selector in [
            ".chat-header",
            ".composer",
            ".message-actions",
            ".dialog",
            ".dialog-body",
            ".navigation.mobile-open",
            ".conversation-menu",
        ]:
            for element in page.locator(selector).all():
                if not element.is_visible():
                    continue
                box = element.evaluate("""el => ({
                    x: el.getBoundingClientRect().left,
                    right: el.getBoundingClientRect().right,
                    width: el.clientWidth, scrollWidth: el.scrollWidth
                })""")
                assert box["scrollWidth"] <= box["width"] + 1, (selector, box)
                assert box["x"] >= 0 and box["right"] <= width + 1, (selector, box)

    def open_navigation(page, width):
        if width <= 700:
            page.get_by_role("button", name="Toggle navigation", exact=True).click()
            assert page.locator(".chat-area").evaluate("el => el.inert")
        expect(page.locator(".navigation")).to_be_visible()

    def open_history(page, archived):
        page.get_by_role("button", name="Settings", exact=True).click()
        page.get_by_role("button", name="Data & history", exact=True).click()
        page.get_by_role(
            "button",
            name="Archived conversations" if archived else "All conversations",
            exact=True,
        ).click()
        heading = page.get_by_role("heading", name="All conversations", exact=True)
        expect(heading).to_be_focused()
        assert heading.evaluate("el => getComputedStyle(el).outlineStyle") == "none"

    with sync_playwright() as p:
        browser = p.chromium.launch(
            executable_path=args.chromium, headless=True, args=["--no-sandbox"]
        )
        for theme in ["light", "dark"]:
            for width in [1440, 1024, 900, 850, 701, 700, 390, 320]:
                print(f"{theme}: {width}px", flush=True)
                page = load(browser, width, theme, touch=width <= 700)
                prefix = f"{theme}-{width}"
                check_layout(page, width)
                if width <= 700:
                    writing_width = page.locator(".composer textarea").bounding_box()["width"]
                    composer_width = page.locator(".composer").bounding_box()["width"]
                    assert writing_width >= composer_width - 24
                assert page.locator(".chat-header .web-control").count() == 0
                assert page.locator(".composer .web-control").count() == 0
                assert page.get_by_role("button", name="Add files or choose a mode", exact=True).count() == 1
                assert page.locator(".message-foot-route").count() == 0
                expect(page.get_by_role("region", name="Request details")).to_have_count(0)
                quote = page.locator("blockquote").first
                assert quote.evaluate("el => getComputedStyle(el).color") == page.locator(
                    ".message.assistant"
                ).first.evaluate("el => getComputedStyle(el).color")
                user = page.locator(".message.user")
                assistant = page.locator(".message.assistant")
                assert user.bounding_box()["width"] < assistant.bounding_box()["width"]
                screenshot(page, f"{prefix}-chat")

                if width > 700:
                    actions = assistant.locator(".message-actions")
                    page.mouse.move(width - 2, 2)
                    page.wait_for_function(
                        'getComputedStyle(document.querySelector(".assistant .message-actions")).opacity === "0"'
                    )
                    # Hover may scroll a tall response into view. Measure its
                    # position in the document, independently of that scroll.
                    before = assistant.evaluate(
                        "el => [el.offsetTop, el.offsetWidth, el.offsetHeight]"
                    )
                    assistant.hover()
                    expect(actions).to_have_css("opacity", "1")
                    after = assistant.evaluate(
                        "el => [el.offsetTop, el.offsetWidth, el.offsetHeight]"
                    )
                    assert before == after, (before, after)
                    screenshot(page, f"{prefix}-hover")
                    page.mouse.move(width - 2, 2)
                    page.keyboard.press("Tab")
                    assistant.get_by_role("button", name="Copy", exact=True).focus()
                    expect(actions).to_have_css("opacity", "1")
                    assert assistant.get_by_role("button", name="Copy", exact=True).evaluate(
                        'el => el.matches(":focus-visible")'
                    )
                    screenshot(page, f"{prefix}-message-focus")
                else:
                    expect(assistant.locator(".message-actions")).to_have_css("opacity", "1")
                    for button in assistant.locator(".message-actions button").all():
                        assert button.bounding_box()["height"] >= 44

                assistant.get_by_role("button", name="Request details").click()
                expect(page.get_by_role("region", name="Request details")).to_be_visible()
                expect(page.get_by_role("region", name="Request details")).to_contain_text(
                    "reported"
                )
                assistant.get_by_role("button", name="Request details").click()
                open_navigation(page, width)
                expect(page.get_by_role("button", name="Archived conversations")).to_have_count(0)
                expect(
                    page.locator(".nav-bottom").get_by_role("button", name="Usage", exact=True)
                ).to_be_visible()
                recents = page.locator("#recent-nav")
                selected = recents.locator('[aria-current="page"]')
                selected_title = selected.inner_text()
                expect(recents.locator(".conversation-nav-item")).to_have_count(5)
                recents.get_by_role("button", name="Show more", exact=True).click()
                expect(recents.locator(".conversation-nav-item")).to_have_count(10)
                expect(page.get_by_role("button", name="Back to navigation")).to_have_count(0)
                expect(page.get_by_role("combobox", name="Conversation status")).to_have_count(0)
                assert selected.inner_text() == selected_title
                screenshot(page, f"{prefix}-expanded-recents")
                selected.evaluate("el => el.scrollIntoView({block: 'center'})")
                selected.focus()
                page.keyboard.press("Tab")
                trigger = page.get_by_role("button", name=f"Actions for {selected_title}")
                expect(trigger).to_be_focused()
                expect(trigger).to_have_css("opacity", "1")
                page.keyboard.press("Enter")
                expect(page.get_by_role("menuitem", name="Rename")).to_be_focused()
                check_layout(page, width)
                screenshot(page, f"{prefix}-row-menu")
                page.keyboard.press("Escape")
                expect(trigger).to_be_focused()

                open_history(page, False)
                for label in [
                    "Today",
                    "Yesterday",
                    "Previous 7 days",
                    "Previous 30 days",
                    "Older",
                ]:
                    expect(page.get_by_role("heading", name=label, exact=True)).to_have_count(1)
                expect(page.locator(".nav-results")).not_to_contain_text("Ordinary chat")
                expect(
                    page.get_by_role("button", name="Technical conversation", exact=True).locator(
                        "small"
                    )
                ).to_have_count(0)
                screenshot(page, f"{prefix}-history")
                page.keyboard.press("Shift+Tab")
                expected_previous = "Close navigation" if width <= 700 else "Collapse sidebar"
                expect(
                    page.locator(".navigation").get_by_role("button", name=expected_previous)
                ).to_be_focused()
                page.get_by_role("button", name="Back to navigation").click()
                open_history(page, True)
                expect(page.get_by_role("combobox", name="Conversation status")).to_have_text(
                    "Archived chats"
                )
                if width > 700:
                    page.get_by_role("button", name="Archived research 1", exact=True).hover()
                page.get_by_role("button", name="Actions for Archived research 1").click()
                expect(page.get_by_role("menuitem", name="Rename")).to_be_focused()
                expect(page.get_by_role("menuitem", name="Restore")).to_be_visible()
                screenshot(page, f"{prefix}-archive")
                page.keyboard.press("Escape")
                page.get_by_role("button", name="Search conversations", exact=True).click()
                page.get_by_role("textbox", name="Search conversations").fill("assumptions")
                expect(page.locator(".search-result")).to_have_count(2)
                page.get_by_role("button", name="Back to navigation").click()
                page.get_by_role("button", name="Back to navigation").click()
                footer = page.locator(".nav-bottom")
                settings_bounds = footer.get_by_role(
                    "button", name="Settings", exact=True
                ).bounding_box()
                usage_button = footer.get_by_role("button", name="Usage", exact=True)
                usage_bounds = usage_button.bounding_box()
                assert abs(settings_bounds["y"] - usage_bounds["y"]) < 1
                assert usage_bounds["x"] >= settings_bounds["x"] + settings_bounds["width"]
                usage_button.click()
                expect(
                    page.get_by_role("dialog", name="Usage and cost", exact=True)
                ).to_be_visible()
                assert page.locator(".app-shell").evaluate("el => el.inert")
                check_layout(page, width)
                screenshot(page, f"{prefix}-usage")
                page.get_by_role("dialog", name="Usage and cost").get_by_role(
                    "button", name="Close", exact=True
                ).click()
                assert not page.locator(".app-shell").evaluate("el => el.inert")
                if width <= 700:
                    page.locator(".navigation").get_by_role(
                        "button", name="Close navigation", exact=True
                    ).click()
                else:
                    page.get_by_role("button", name="Collapse sidebar", exact=True).click()
                expect(page.locator(".navigation")).not_to_be_visible()
                check_layout(page, width)
                screenshot(page, f"{prefix}-sidebar-closed")
                page.locator(".attachment-file-input").set_input_files(
                    {
                        "name": "draft-notes.md",
                        "mimeType": "text/markdown",
                        "buffer": b"Synthetic notes",
                    }
                )
                expect(page.get_by_role("button", name="Remove draft-notes.md")).to_be_visible()
                message = page.get_by_role("textbox", name="Message", exact=True)
                message.fill(("A growing draft with an attachment.\n" * 25).strip())
                check_layout(page, width)
                screenshot(page, f"{prefix}-composer-attachment")
                page.get_by_role("button", name="Remove draft-notes.md").click()
                message.fill("Synthetic keyboard send")
                message.press("Shift+Enter")
                assert message.input_value().endswith("\n")
                message.press("Enter")
                expect(page.get_by_role("button", name="Stop", exact=True)).to_be_visible()
                page.get_by_role("button", name="Stop", exact=True).click()
                expect(page.get_by_role("button", name="Stop", exact=True)).to_have_count(0)
                results.append(
                    {"theme": theme, "width": width, "touch": width <= 700, "status": "passed"}
                )
                page.context.close()

            # A touch-capable larger window must expose controls without hovering.
            page = load(browser, 900, theme, touch=True)
            expect(page.locator(".assistant .message-actions")).to_have_css("opacity", "1")
            expect(
                page.get_by_role("button", name="Actions for Technical conversation")
            ).to_have_css("opacity", "1")
            screenshot(page, f"{theme}-900-touch")
            page.context.close()

            page = load(browser, 1440, theme)
            page.goto(f"{args.base_url}/tests/qa.html?count=1000&theme={theme}&long=true")
            page.wait_for_function('document.querySelector("#app").dataset.qaMounted === "120"')
            scroll = page.locator(".chat-scroll")
            scroll.evaluate("el => el.scrollTop = 0")
            scroll.dispatch_event("scroll")
            latest = page.get_by_role("button", name="Jump to latest")
            expect(latest).to_be_visible()
            assert latest.bounding_box()["width"] < 110
            assert latest.evaluate("el => getComputedStyle(el).boxShadow") == "none"
            screenshot(page, f"{theme}-long-latest")
            latest.click()
            expect(latest).to_have_count(0)
            page.get_by_role("button", name="Collapse sidebar").click()
            expect(page.locator(".navigation")).not_to_be_visible()
            check_layout(page, 1440)
            screenshot(page, f"{theme}-long-sidebar-closed")
            page.context.close()

            for navigation in ["empty", "personal", "populated"]:
                page = load(browser, 390, theme, touch=True)
                page.goto(
                    f"{args.base_url}/tests/qa.html?count=2&theme={theme}&navigation={navigation}&labels=long"
                )
                if navigation == "empty":
                    page.get_by_role("button", name="New chat", exact=True).first.click()
                page.get_by_role("textbox", name="Message", exact=True).wait_for()
                check_layout(page, 390)
                open_navigation(page, 390)
                if navigation != "populated":
                    expect(page.get_by_role("heading", name="Folders", exact=True)).to_have_count(
                        0
                    )
                    page.get_by_role("button", name="Add", exact=True).click()
                    expect(
                        page.get_by_role("menuitem", name="New folder", exact=True)
                    ).to_be_visible()
                    expect(
                        page.get_by_role("menuitem", name="New assistant", exact=True)
                    ).to_be_visible()
                screenshot(page, f"{theme}-390-{navigation}")
                page.context.close()

            page = load(browser, 390, theme, touch=True)
            page.goto(f"{args.base_url}/tests/qa.html?count=4&theme={theme}")
            page.wait_for_function('document.querySelectorAll("[data-message-id]").length === 4')
            page.locator(".chat-scroll").evaluate("el => el.scrollTop = 0")
            screenshot(page, f"{theme}-390-turns")
            check_layout(page, 390)
            page.context.close()

        assert not errors, errors
        browser.close()
    (args.output / "results.json").write_text(
        json.dumps({"matrix": results, "browser_errors": errors}, indent=2) + "\n"
    )
    print(
        f"Passed {len(results)} theme/width cases, touch, keyboard, menus, history, Usage and long conversations."
    )


if __name__ == "__main__":
    main()
