"""Offline Chromium QA for Batch C's composer and native response surfaces.

uv run --with playwright python tests/feature-batch-c-qa.py
"""
import argparse
import json
from pathlib import Path
from playwright.sync_api import expect, sync_playwright


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base-url', default='http://127.0.0.1:1420')
    parser.add_argument('--output', type=Path, default=Path('.internal/test-results/feature-batch-c/browser'))
    parser.add_argument('--chromium', default='/usr/bin/google-chrome')
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    results = []
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=args.chromium, headless=True, args=['--no-sandbox'])
        for theme in ['light', 'dark']:
            for width, height in [(1600, 1000), (1366, 768), (900, 900), (700, 844), (390, 844), (320, 640)]:
                print(f'{theme}: {width}x{height}', flush=True)
                context = browser.new_context(viewport={'width': width, 'height': height}, has_touch=width <= 700, is_mobile=width <= 700, timezone_id='America/Sao_Paulo')
                page = context.new_page()
                errors = []
                page.on('pageerror', lambda error: errors.append(str(error)))
                page.route('https://**/*', lambda route: route.abort())
                page.goto(f'{args.base_url}/tests/qa.html?count=18&batch=c&theme={theme}')
                message = page.get_by_role('textbox', name='Message', exact=True)
                message.wait_for()
                page.evaluate('document.fonts.ready')
                prefix = f'{theme}-{width}x{height}'
                activate = lambda locator: locator.tap() if width <= 700 else locator.click()
                shot = lambda label: page.screenshot(path=str(args.output / f'{prefix}-{label}.png'), animations='disabled')
                trigger = page.get_by_role('button', name='Add files or choose a mode', exact=True)
                page.get_by_role('button', name='Remove Web', exact=True).click()
                expect(page.locator('.attach-button,.web-control')).to_have_count(0)
                shot('composer-idle')
                trigger.focus()
                page.keyboard.press('Enter')
                menu = page.get_by_role('menu', name='Composer capabilities')
                expect(menu).to_be_visible()
                bounds = menu.bounding_box()
                assert bounds['x'] >= 0 and bounds['y'] >= 0 and bounds['x'] + bounds['width'] <= width + 1 and bounds['y'] + bounds['height'] <= height + 1
                shot('launcher')
                page.keyboard.press('ArrowDown')
                expect(menu.get_by_role('menuitemcheckbox', name='Study', exact=False)).to_be_focused()
                page.keyboard.press('Escape')
                expect(trigger).to_be_focused()
                activate(trigger)
                activate(page.locator('.chat-header strong'))
                expect(menu).to_have_count(0)
                for mode in ['Study', 'Visual', 'Web']:
                    activate(trigger)
                    activate(menu.get_by_role('menuitemcheckbox', name=mode, exact=False))
                    shot(f'selected-{mode.lower()}')
                expect(page.get_by_role('button', name='Remove Study mode')).to_be_visible()
                expect(page.get_by_role('button', name='Remove Visual mode')).to_be_visible()
                expect(page.get_by_role('button', name='Remove Web', exact=True)).to_be_visible()
                activate(trigger)
                with page.expect_file_chooser() as chooser:
                    activate(menu.get_by_role('menuitem', name='Add files', exact=False))
                chooser.value.set_files({'name': 'observations.csv', 'mimeType': 'text/csv', 'buffer': b'condition,count\nA,18\nB,27\n'})
                expect(page.get_by_label('Draft attachments')).to_contain_text('observations.csv')
                expect(page.get_by_role('button', name='Remove Study mode')).to_be_visible()
                message.fill('Keep this draft while answering a checkpoint.')
                shot('file-study-visual-web')
                page.get_by_role('button', name='Remove observations.csv').click()
                surfaces = page.locator('.message-surface')
                expect(surfaces).to_have_count(9)
                for index, name in enumerate(['bar', 'line', 'scatter', 'pie', 'flow', 'hierarchy', 'timeline', 'short-text', 'multiple-choice']):
                    surface = surfaces.nth(index)
                    page.get_by_role('region', name='Conversation history', exact=True).dispatch_event('wheel', {'deltaY': 1})
                    surface.scroll_into_view_if_needed()
                    if index < 4:
                        expect(surface.locator('svg')).to_be_visible()
                        point = surface.locator('.chart-mark').first
                        point.focus()
                        expect(surface.locator('.chart-value')).not_to_contain_text('Focus or hover')
                        surface.locator('summary').click()
                        expect(surface.get_by_role('table')).to_be_visible()
                        assert surface.get_by_role('row').count() == 4
                    elif index in [4, 5]:
                        expect(surface.locator('.native-diagram')).to_be_visible()
                        surface.locator('summary').click()
                        expect(surface.get_by_label('Connections')).to_be_visible()
                    elif index == 6:
                        expect(surface.locator('.native-timeline > li')).to_have_count(3)
                    elif index == 7:
                        expect(surface.get_by_role('button', name='Submit answer')).to_be_disabled()
                        surface.get_by_role('button', name='Hint', exact=True).click()
                        expect(surface.get_by_text('Follow the move into the function.', exact=True)).to_be_visible()
                        expect(surface.get_by_text('A move transfers ownership to the receiving binding.', exact=True)).to_have_count(0)
                        surface.get_by_role('textbox', name='Your answer').fill('The binding inside process.')
                    else:
                        surface.get_by_role('radio', name='The binding inside process', exact=True).check()
                    assert page.evaluate('document.documentElement.scrollWidth') <= width
                    # Lazy rendering changes height. Align the finished surface
                    # after reflow and capture the viewport, avoiding Chromium's
                    # clipped element screenshots inside nested scroll regions.
                    surface.evaluate("el => { const scroll=el.closest('.chat-scroll'); scroll.scrollTop += el.getBoundingClientRect().top-scroll.getBoundingClientRect().top; }")
                    page.evaluate('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))')
                    shot(name)
                if theme == 'light' and width == 1366:
                    short = surfaces.nth(7)
                    short.get_by_role('button', name='Submit answer').click()
                    expect(page.locator('.message.user').last).to_contain_text('Answer to “Short text · ownership”:')
                    expect(message).to_have_value('Keep this draft while answering a checkpoint.')
                    expect(surfaces.nth(8).get_by_role('button', name='Submit answer')).to_be_disabled()
                    expect(page.get_by_role('button', name='Remove Visual mode')).to_be_visible()
                    page.get_by_role('button', name='Stop', exact=True).click()
                assert page.evaluate('document.documentElement.scrollWidth') <= width
                assert not errors, errors
                results.append({'theme': theme, 'width': width, 'height': height, 'surfaces': 9, 'javascriptErrors': errors})
                context.close()
        browser.close()
    (args.output / 'results.json').write_text(json.dumps(results, indent=2) + '\n')


if __name__ == '__main__':
    main()
