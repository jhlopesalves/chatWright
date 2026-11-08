"""Offline Chromium product acceptance for native visual explainers.

uv run --with playwright python tests/feature-batch-c1-qa.py
No provider requests or native user data are used.
"""
import argparse
import json
from pathlib import Path
from playwright.sync_api import expect, sync_playwright


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base-url', default='http://127.0.0.1:1420')
    parser.add_argument('--output', type=Path, default=Path('.internal/test-results/feature-batch-c1'))
    parser.add_argument('--chromium', default='/usr/bin/google-chrome')
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    results, palettes, role_contrasts = [], {}, {}
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=args.chromium, headless=True, args=['--no-sandbox'])
        for theme in ['light', 'dark']:
            for width, height in [(1600, 1000), (1366, 768), (900, 900), (700, 844), (390, 844), (320, 640)]:
                print(f'{theme}: {width}x{height}', flush=True)
                context = browser.new_context(viewport={'width': width, 'height': height}, has_touch=width <= 700, is_mobile=width <= 700, timezone_id='America/Sao_Paulo')
                page = context.new_page()
                errors, external = [], []
                page.on('pageerror', lambda error: errors.append(str(error)))
                page.route('https://**/*', lambda route: (external.append(route.request.url), route.abort())[-1])
                page.goto(f'{args.base_url}/tests/qa.html?count=8&batch=c1&theme={theme}')
                composer = page.get_by_role('textbox', name='Message', exact=True)
                composer.wait_for()
                page.evaluate('document.fonts.ready')
                composer.fill('Keep my draft while I explore the visual.')
                initial_messages = page.locator('.message').count()
                surfaces = page.locator('.message-surface')
                expect(surfaces).to_have_count(4)
                array, board, comparison, diagram = [surfaces.nth(i) for i in range(4)]

                def align(surface):
                    page.get_by_role('region', name='Conversation history', exact=True).dispatch_event('wheel', {'deltaY': 1})
                    surface.scroll_into_view_if_needed()
                    page.wait_for_timeout(200)  # allow deferred content and bounded transitions to settle
                    surface.evaluate("el => {const scroll=el.closest('.chat-scroll');scroll.scrollTop += el.getBoundingClientRect().top-scroll.getBoundingClientRect().top-12;}")
                    page.evaluate('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))')

                def shot(surface, label):
                    align(surface)
                    page.screenshot(path=str(args.output / f'{theme}-{width}x{height}-{label}.png'), animations='disabled')

                def layout():
                    assert page.evaluate('document.documentElement.scrollWidth') <= width
                    expect(composer).to_have_value('Keep my draft while I explore the visual.')
                    assert page.locator('.message').count() == initial_messages
                    for control in page.locator('.explainer-controls button').all():
                        if control.is_visible() and width <= 700:
                            box = control.bounding_box()
                            assert box['height'] >= 44 and box['width'] >= 44, box

                align(array)
                expect(array.locator('.sequence-cell')).to_have_count(5)
                indices = array.locator('.sequence-index').all()
                for cell, index in zip(array.locator('.sequence-cell').all(), indices):
                    c, i = cell.bounding_box(), index.bounding_box()
                    assert abs(c['x'] + c['width']/2 - i['x'] - i['width']/2) <= 1
                expect(array.get_by_role('button', name='Previous', exact=True)).to_be_disabled()
                next_button = array.get_by_role('button', name='Next', exact=True)
                next_button.focus()
                page.keyboard.press('Enter')
                expect(array.locator('.sequence-cell[data-role="active"]')).to_have_attribute('data-item-id', 'a2')
                expect(array.locator('.sequence-pointer')).to_have_attribute('data-target', 'a2')
                expect(array.get_by_text('Step 2 of 8', exact=True)).to_be_visible()
                shot(array, 'rust-array-indexing')
                active = array.locator('.sequence-cell[data-role="active"]')
                neutral = array.locator('.sequence-cell[data-role="neutral"]').first
                colours = active.evaluate("el=>({bg:getComputedStyle(el).backgroundColor,ink:getComputedStyle(el).color,weight:getComputedStyle(el).fontWeight,shadow:getComputedStyle(el).boxShadow})")
                assert colours['bg'] != neutral.evaluate('el=>getComputedStyle(el).backgroundColor')
                assert int(colours['weight']) >= 600 and colours['shadow'] != 'none'
                palettes[theme] = colours
                if width == 1600:
                    role_contrasts[theme] = page.evaluate(r'''() => {
                        const lum = s => {const c=s.match(/[\d.]+/g).slice(0,3).map(Number).map(x=>{x/=255;return x<=.04045?x/12.92:((x+.055)/1.055)**2.4});return c[0]*.2126+c[1]*.7152+c[2]*.0722};
                        return Object.fromEntries(['active','selected','range','source','target','success','warning','muted'].map(role=>{
                            const el=document.createElement('span');el.className='visual-role';el.dataset.role=role;el.style.cssText='color:var(--visual-ink);background:var(--visual-bg);position:fixed;visibility:hidden';document.body.append(el);
                            const css=getComputedStyle(el),a=lum(css.color),b=lum(css.backgroundColor);el.remove();return [role,(Math.max(a,b)+.05)/(Math.min(a,b)+.05)];
                        }));
                    }''')
                    assert all(ratio >= 4.5 for ratio in role_contrasts[theme].values()), role_contrasts[theme]

                # Numeric contrast check for the displayed role text, rather than exact RGB snapshots.
                contrast = active.evaluate(r'''el=>{
                    const rgb=s=>s.match(/[\d.]+/g).slice(0,3).map(Number).map(x=>{x/=255;return x<=.04045?x/12.92:((x+.055)/1.055)**2.4});
                    const lum=s=>{const c=rgb(s);return c[0]*.2126+c[1]*.7152+c[2]*.0722};
                    const a=lum(getComputedStyle(el).color),b=lum(getComputedStyle(el).backgroundColor);return (Math.max(a,b)+.05)/(Math.min(a,b)+.05);
                }''')
                assert contrast >= 4.5, contrast
                next_button.click()
                expect(array.locator('.sequence-slot.in-range')).to_have_count(3)
                r = array.locator('.sequence-range')
                expect(r).to_have_attribute('data-start', 'a1')
                expect(r).to_have_attribute('data-end', 'a3')
                expect(r).to_contain_text('&arr[1..4]')
                assert r.evaluate('el=>getComputedStyle(el).borderBottomStyle') == 'solid'
                rb, first, last = r.bounding_box(), array.locator('.sequence-cell').nth(1).bounding_box(), array.locator('.sequence-cell').nth(3).bounding_box()
                assert abs(rb['x'] - first['x']) <= 2 and abs(rb['x'] + rb['width'] - last['x'] - last['width']) <= 2
                shot(array, 'rust-array-slicing')
                for i in range(5):
                    next_button.click()
                    expect(array.locator('.sequence-cell[data-role="active"]')).to_have_attribute('data-item-id', f'a{i}')
                    pointer = array.locator('.sequence-pointer')
                    expect(pointer).to_have_attribute('data-target', f'a{i}')
                    page.wait_for_function("() => !document.querySelector('.sequence-pointer').getAnimations().length")  # settle the state transition
                    viewport, cell = array.locator('.sequence-viewport').bounding_box(), array.locator('.sequence-cell[data-role="active"]').bounding_box()
                    assert cell['x'] >= viewport['x'] - 2 and cell['x'] + cell['width'] <= viewport['x'] + viewport['width'] + 2
                    pb = pointer.bounding_box()
                    assert abs(pb['x']+pb['width']/2-cell['x']-cell['width']/2) <= 1
                    if i == 2:
                        shot(array, 'rust-array-iteration')
                expect(next_button).to_be_disabled()
                array.get_by_role('button', name='Reset', exact=True).click()
                expect(array.get_by_text('Step 1 of 8', exact=True)).to_be_visible()
                expect(array.locator('.sequence-cell[data-role="active"]')).to_have_count(0)
                array.get_by_role('button', name='Play', exact=True).click()
                expect(array.get_by_role('button', name='Pause', exact=True)).to_have_attribute('aria-pressed', 'true')
                expect(array.get_by_text('Step 2 of 8', exact=True)).to_be_visible(timeout=2500)
                array.get_by_role('button', name='Pause', exact=True).click()
                array.locator('summary').click()
                expect(array.locator('.explainer-description')).to_contain_text('Pointer arr[2]')
                array.locator('summary').click()
                layout()

                shot(board, 'ownership-state-1')
                expect(board.locator('.state-connection')).to_have_attribute('data-from', 'main-s')
                expect(board.locator('[data-item-id="consume-value"]')).to_have_attribute('aria-hidden', 'true')
                board.get_by_role('button', name='Next', exact=True).click()
                expect(board.locator('.state-edge-copy:not([aria-hidden="true"]) .state-connection')).to_have_attribute('data-from', 'consume-value')
                expect(board.locator('[data-item-id="main-s"]')).to_have_attribute('data-role', 'muted')
                shot(board, 'ownership-state-2')
                assert board.locator('[data-item-id="main-s"] .state-item-box').evaluate('el=>getComputedStyle(el).strokeDasharray') != 'none'
                board.locator('summary').click()
                expect(board.locator('.explainer-description')).to_contain_text('consume.value → "hello"')
                board.locator('summary').click()
                layout()

                shot(comparison, 'comparison-mobile' if width <= 700 else 'comparison-wide')
                panels = comparison.locator('.comparison-panel')
                a, b = panels.nth(0).bounding_box(), panels.nth(1).bounding_box()
                if width <= 700:
                    assert b['y'] >= a['y'] + a['height']
                else:
                    assert abs(a['y'] - b['y']) < 1 and b['x'] > a['x']
                assert comparison.locator('[data-role="selected"]').evaluate('el=>getComputedStyle(el).backgroundColor') != comparison.locator('[data-role="neutral"]').evaluate('el=>getComputedStyle(el).backgroundColor')
                if width <= 700:
                    panels.nth(1).scroll_into_view_if_needed()
                    page.screenshot(path=str(args.output / f'{theme}-{width}x{height}-comparison-second-panel.png'), animations='disabled')
                comparison.locator('summary').click()
                expect(comparison.locator('.explainer-description')).to_contain_text('Owns its allocation')
                comparison.locator('summary').click()
                layout()
                shot(diagram, 'diagram-roles')
                expect(diagram.locator('g[data-role="active"]')).to_have_count(1)
                assert diagram.locator('g[data-role="active"] rect').evaluate('el=>parseFloat(getComputedStyle(el).strokeWidth)') >= 3
                layout()
                trigger = page.get_by_role('button', name='Add files or choose a mode', exact=True)
                for mode in ['Study', 'Visual']:
                    trigger.click()
                    page.get_by_role('menuitemcheckbox', name=mode, exact=False).click()
                expect(page.get_by_role('button', name='Remove Study mode')).to_be_visible()
                expect(page.get_by_role('button', name='Remove Visual mode')).to_be_visible()
                page.screenshot(path=str(args.output / f'{theme}-{width}x{height}-visual-mode-composer.png'))
                layout()
                assert not errors, errors
                assert not external, external
                results.append({'theme': theme, 'width': width, 'height': height, 'surfaces': 4, 'activeTextContrast': contrast, 'javascriptErrors': errors, 'externalRequests': external})
                context.close()
        assert palettes['dark']['bg'] != palettes['light']['bg']
        for width in [1600, 1366, 900, 700, 390, 320]:
            context = browser.new_context(viewport={'width': width, 'height': 844})
            page = context.new_page()
            page.goto(f'{args.base_url}/tests/qa.html?batch=c1&theme=dark&sequence=long')
            array = page.locator('.message-surface').first
            array.scroll_into_view_if_needed()
            expect(array.locator('.sequence-cell')).to_have_count(60)
            viewport = array.locator('.sequence-viewport')
            assert viewport.evaluate('el=>el.scrollWidth>el.clientWidth')
            array.get_by_role('button', name='Next', exact=True).click()
            expect(array.locator('.sequence-cell[data-role="active"]')).to_have_attribute('data-item-id', 'item-59')
            assert viewport.evaluate('el=>el.scrollLeft>0')
            vb, cb = viewport.bounding_box(), array.locator('.sequence-cell[data-role="active"]').bounding_box()
            assert cb['x'] >= vb['x']-2 and cb['x']+cb['width'] <= vb['x']+vb['width']+2
            assert page.evaluate('document.documentElement.scrollWidth') <= width
            array.get_by_role('button', name='Reset', exact=True).click()
            expect(array.locator('.sequence-cell[data-role="active"]')).to_have_attribute('data-item-id', 'item-0')
            assert viewport.evaluate('el=>el.scrollLeft') == 0
            context.close()

        # Reduced-motion users keep discrete controls without visual transitions.
        context = browser.new_context(viewport={'width': 390, 'height': 844}, reduced_motion='reduce')
        page = context.new_page()
        page.goto(f'{args.base_url}/tests/qa.html?batch=c1&theme=dark')
        array = page.locator('.message-surface').first
        array.scroll_into_view_if_needed()
        array.get_by_role('button', name='Next', exact=True).click()
        assert array.locator('.sequence-cell').first.evaluate('el=>getComputedStyle(el).transitionDuration') == '0s'
        context.close()
        browser.close()
    (args.output / 'results.json').write_text(json.dumps({'matrix': results, 'palettes': palettes, 'reducedMotion': 'passed', 'largeSequences': '60 cells at all six widths', 'semanticRoleTextContrast': role_contrasts}, indent=2) + '\n')


if __name__ == '__main__':
    main()
