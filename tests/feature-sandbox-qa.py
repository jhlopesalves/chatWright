"""Offline Chromium feature and sandbox checks; run against `pnpm dev`.

uv run --with playwright python tests/feature-sandbox-qa.py
"""

import argparse
import json
from pathlib import Path

from playwright.sync_api import expect, sync_playwright

NONCE = 'offline-artifact-script-nonce'
# Model the production policy, including Tauri's per-response nonce. A relaxed
# Vite document alone cannot establish that inherited Blob CSP works in release.
CSP = (
    "default-src 'self'; frame-src blob:; object-src 'none'; "
    "img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; "
    f"script-src 'self' 'nonce-{NONCE}'"
)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base-url', default='http://127.0.0.1:1420')
    parser.add_argument('--output', type=Path, default=Path('.internal/test-results/feature-sandbox'))
    parser.add_argument('--chromium', default='/usr/bin/google-chrome')
    parser.add_argument('--security-only', action='store_true')
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    results = []

    def secure_document(route):
        response = route.fetch()
        body = response.text().replace(
            '<meta charset="UTF-8" />',
            f'<meta charset="UTF-8" /><meta name="artifact-script-nonce" content="{NONCE}">',
        )
        route.fulfill(response=response, body=body, headers={**response.headers, 'content-security-policy': CSP})

    def screenshot(page, name):
        page.screenshot(path=str(args.output / f'{name}.png'), animations='disabled')

    def layout(page, width):
        assert page.evaluate('document.documentElement.scrollWidth') <= width
        for element in page.locator('.artifact-panel, .artifact-toolbar, .historical-editor, .composer').all():
            if not element.is_visible():
                continue
            box = element.evaluate('el => ({left:el.getBoundingClientRect().left,right:el.getBoundingClientRect().right,width:el.clientWidth,scroll:el.scrollWidth})')
            assert box['left'] >= 0 and box['right'] <= width + 1, box
            assert box['scroll'] <= box['width'] + 1, box

    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=args.chromium, headless=True, args=['--no-sandbox'])
        for theme in ([] if args.security_only else ['light', 'dark']):
            for width in [1600, 1320, 1024, 700, 390, 320]:
                print(f'{theme}: {width}px', flush=True)
                context = browser.new_context(viewport={'width': width, 'height': 950 if width > 700 else 844}, timezone_id='America/Sao_Paulo', has_touch=width <= 700)
                context.grant_permissions(['clipboard-read', 'clipboard-write'])
                page = context.new_page()
                page.add_init_script('''
                    window.__qaObjectUrls = new Set();
                    const create = URL.createObjectURL.bind(URL), revoke = URL.revokeObjectURL.bind(URL);
                    URL.createObjectURL = value => { const url = create(value); window.__qaObjectUrls.add(url); return url; };
                    URL.revokeObjectURL = url => { window.__qaObjectUrls.delete(url); revoke(url); };
                ''')
                page.route('**/tests/qa.html?*', secure_document)
                errors = []
                page.on('pageerror', lambda error: errors.append(str(error)))
                page.goto(f'{args.base_url}/tests/qa.html?count=4&batch=a&theme={theme}')
                composer = page.get_by_role('textbox', name='Message', exact=True)
                composer.wait_for()
                page.evaluate('document.fonts.ready')
                prefix = f'{theme}-{width}'
                # A real browser clipboard write and platform paste shortcut, not
                # only a synthetic paste event, exercise screenshot ingestion.
                composer.fill('Preserve the typed draft')
                screenshot_png = page.locator('.chat-header').screenshot()
                page.evaluate('''async bytes => {
                    const blob = new Blob([Uint8Array.from(bytes)], {type:'image/png'});
                    await navigator.clipboard.write([new ClipboardItem({'image/png':blob})]);
                }''', list(screenshot_png))
                composer.focus()
                composer.press('Control+v')
                draft = page.get_by_label('Draft attachments', exact=True)
                expect(draft.locator('img')).to_have_count(1)
                expect(composer).to_have_value('Preserve the typed draft')
                layout(page, width)
                screenshot(page, f'{prefix}-pasted-draft')
                draft.get_by_role('button', name='Remove', exact=False).click()
                expect(draft).to_have_count(0)

                original_width = page.locator('.chat-area').bounding_box()['width']
                first_message = page.locator('.message.assistant').first
                first_message.hover()
                first_message.get_by_role('button', name='Open Artifact', exact=True).click()
                expect(page.locator('iframe[title="Artifact preview"]')).to_have_count(0)
                page.get_by_role('button', name='Run', exact=True).click()
                panel = page.get_by_label('Artifact', exact=True)
                preview = page.frame_locator('iframe[title="Artifact preview"]')
                expect(preview.get_by_role('heading', name='Counter', exact=True)).to_be_visible()
                expect(page.locator('iframe[title="Artifact preview"]')).to_have_attribute('sandbox', 'allow-scripts')
                preview.get_by_role('button', name='Increment', exact=True).click()
                expect(preview.locator('output')).to_have_text('1')
                layout(page, width)
                if width >= 1280:
                    assert panel.bounding_box()['x'] >= page.locator('.chat-area').bounding_box()['x'] + page.locator('.chat-area').bounding_box()['width'] - 1
                    assert page.locator('.chat-area').bounding_box()['width'] >= 450
                else:
                    assert page.locator('.chat-area').evaluate('el => el.inert')
                    if width <= 700:
                        assert panel.bounding_box()['width'] == width
                screenshot(page, f'{prefix}-preview')
                page.get_by_role('tab', name='Console', exact=True).click()
                expect(page.get_by_label('Artifact console entries')).to_contain_text('count 1')
                screenshot(page, f'{prefix}-console')
                page.get_by_role('tab', name='Code', exact=True).click()
                page.get_by_role('textbox', name='Artifact HTML source').fill('<h1>Edited prototype</h1><div id="result"></div>')
                page.get_by_role('button', name='CSS', exact=True).click()
                page.get_by_role('textbox', name='Artifact CSS source').fill('h1 { color: rgb(12, 34, 56) }')
                page.get_by_role('button', name='JavaScript', exact=True).click()
                page.get_by_role('textbox', name='Artifact JavaScript source').fill('document.querySelector("#result").textContent="edited script"; console.warn("edited run")')
                screenshot(page, f'{prefix}-code')
                # Hidden iframe remains the previous explicit run while editing.
                assert page.locator('iframe').get_attribute('src').startswith('blob:')
                page.get_by_role('button', name='Run', exact=True).click()
                page.get_by_role('tab', name='Preview', exact=True).click()
                expect(preview.get_by_role('heading', name='Edited prototype')).to_have_css('color', 'rgb(12, 34, 56)')
                expect(preview.locator('#result')).to_have_text('edited script')
                page.get_by_role('tab', name='Code', exact=True).click()
                page.get_by_role('textbox', name='Artifact JavaScript source').fill('throw new Error("contained runtime error")')
                page.get_by_role('button', name='Run', exact=True).click()
                page.get_by_role('tab', name='Console', exact=True).click()
                expect(page.get_by_label('Artifact console entries')).to_contain_text('contained runtime error')
                screenshot(page, f'{prefix}-broken-javascript')
                page.get_by_role('button', name='Clear', exact=True).click()
                expect(page.get_by_text('No console output.', exact=True)).to_be_visible()
                page.get_by_role('button', name='Reset', exact=True).click()
                expect(page.locator('iframe[title="Artifact preview"]')).to_have_count(0)
                assert page.evaluate('window.__qaObjectUrls.size') == 0
                page.get_by_role('button', name='Run', exact=True).click()
                page.get_by_role('tab', name='Preview', exact=True).click()
                expect(preview.get_by_role('heading', name='Counter', exact=True)).to_be_visible()
                if width >= 1280:
                    page.locator('.message.assistant').last.hover()
                    page.locator('.message.assistant').last.get_by_role('button', name='Open Artifact', exact=True).click()
                    expect(page.locator('iframe[title="Artifact preview"]')).to_have_count(0)
                    page.get_by_role('button', name='Run', exact=True).click()
                    expect(preview.get_by_role('heading', name='Second Artifact')).to_be_visible()
                    assert page.evaluate('window.__qaObjectUrls.size') == 1
                    first_message.hover()
                    first_message.get_by_role('button', name='Open Artifact', exact=True).click()
                    expect(page.locator('iframe[title="Artifact preview"]')).to_have_count(0)
                    page.get_by_role('button', name='Run', exact=True).click()
                    expect(preview.get_by_role('heading', name='Counter', exact=True)).to_be_visible()
                page.get_by_role('button', name='Close Artifact', exact=True).click()
                assert page.evaluate('window.__qaObjectUrls.size') == 0
                assert abs(page.locator('.chat-area').bounding_box()['width'] - original_width) < 1
                expect(first_message.get_by_role('button', name='Open Artifact', exact=True)).to_be_focused()
                page.locator('.message.assistant').last.hover()
                page.locator('.message.assistant').last.get_by_role('button', name='Open Artifact', exact=True).click()
                expect(page.locator('iframe[title="Artifact preview"]')).to_have_count(0)
                page.get_by_role('button', name='Run', exact=True).click()
                expect(preview.get_by_role('heading', name='Second Artifact')).to_be_visible()
                page.get_by_role('button', name='Close Artifact', exact=True).click()

                prompt = page.locator('.message.user').first
                prompt.hover()
                prompt.get_by_role('button', name='Edit message', exact=True).click()
                editor = page.get_by_role('textbox', name='Edit user message')
                expect(editor).to_be_focused()
                expect(editor).to_have_value('Build a small counter prototype.')
                expect(page.get_by_role('button', name='Send edited prompt')).to_be_disabled()
                editor.fill('A new historical prompt.\nKeep the original image.')
                layout(page, width)
                screenshot(page, f'{prefix}-inline-edit')
                editor.press('Escape')
                expect(prompt.get_by_role('button', name='Edit message')).to_be_focused()
                prompt.get_by_role('button', name='Edit message').click()
                editor.fill('A new historical prompt.\nKeep the original image.')
                editor.press('Control+Enter')
                expect(page.locator('.branch-provenance')).to_contain_text('Technical conversation')
                expect(page.locator('.message.user')).to_have_count(1)
                expect(page.locator('.message.user')).to_contain_text('A new historical prompt.')
                expect(page.locator('.message.user')).to_contain_text('residuals.png')
                expect(page.get_by_role('button', name='Stop', exact=True)).to_be_visible()
                page.get_by_role('button', name='Stop', exact=True).click()
                expect(page.locator('.message.assistant')).to_have_count(1)
                expect(page.locator('.message.assistant')).not_to_contain_text('Counter')
                screenshot(page, f'{prefix}-edited-branch')
                expect(composer).to_have_value('')
                layout(page, width)
                # Send another real pasted screenshot, then reopen both paths:
                # the edited branch retains its saved image and the original
                # retains all four turns plus its independent unsent draft.
                branch_title = page.locator('.chat-heading > strong').inner_text()
                composer.fill('Describe the pasted screenshot')
                composer.focus()
                composer.press('Control+v')
                expect(page.get_by_label('Draft attachments').locator('img')).to_have_count(1)
                page.get_by_role('button', name='Send', exact=True).click()
                expect(page.get_by_role('button', name='Stop', exact=True)).to_be_visible()
                page.get_by_role('button', name='Stop', exact=True).click()
                saved_name = page.locator('.message.user').last.locator('.attachment-label strong').inner_text()
                assert saved_name.startswith('Screenshot-') and saved_name.endswith('.png')
                if width <= 700:
                    page.get_by_role('button', name='Toggle navigation', exact=True).click()
                page.get_by_role('button', name='Technical conversation', exact=True).click()
                expect(page.locator('.message')).to_have_count(4)
                expect(composer).to_have_value('Preserve the typed draft')
                if width <= 700:
                    page.get_by_role('button', name='Toggle navigation', exact=True).click()
                page.get_by_role('button', name=branch_title, exact=True).click()
                expect(page.locator('.message.user').last).to_contain_text(saved_name)
                expect(page.get_by_label('Draft attachments')).to_have_count(0)
                # Runtime exceptions in the intentionally broken sandbox are
                # expected; no uncaught error may come from the app document.
                assert all('contained runtime error' in error for error in errors), errors
                results.append({'theme': theme, 'width': width, 'status': 'passed'})
                context.close()

        # Dedicated containment probes, under the same inherited release policy.
        page = browser.new_page(viewport={'width': 1600, 'height': 1000})
        page.route('**/tests/qa.html?*', secure_document)
        forbidden_requests = []
        # Playwright reports request events even for resources rejected by CSP.
        # Routing is reached only if the browser actually attempts network I/O.
        def forbidden_route(route):
            forbidden_requests.append(route.request.url)
            route.abort()
        page.route('https://artifact-probe.invalid/**', forbidden_route)
        page.goto(f'{args.base_url}/tests/qa.html?count=2&batch=a')
        page.locator('.message.assistant').hover()
        page.get_by_role('button', name='Open Artifact', exact=True).click()
        expect(page.locator('iframe[title="Artifact preview"]')).to_have_count(0)
        page.get_by_role('button', name='Run', exact=True).click()
        page.get_by_role('tab', name='Code', exact=True).click()
        page.get_by_role('textbox', name='Artifact HTML source').fill('<h1>Security probes</h1><button id="inline" onclick="console.log(\'inline handler\', this.id); return false">Inline handler</button><script>window.__artifactParseProbe = true</script><img src="https://artifact-probe.invalid/image"><script src="https://artifact-probe.invalid/script"></script><iframe src="https://artifact-probe.invalid/frame"></iframe>')
        page.get_by_role('button', name='JavaScript', exact=True).click()
        page.get_by_role('textbox', name='Artifact JavaScript source').fill('''
console.log('opaque origin', self.origin);
for (const [name, action] of [
 ['parent DOM', () => parent.document.body],
 ['parent navigation', () => { top.location.href = 'https://artifact-probe.invalid/top'; }],
 ['local storage', () => localStorage.getItem('secret')],
]) { try { action(); console.error('UNSAFE ' + name); } catch { console.log('blocked ' + name); } }
console.log('Tauri API', typeof window.__TAURI_INTERNALS__, typeof window.__TAURI__, typeof window.ipc);
for (const url of ['https://artifact-probe.invalid/fetch','file:///etc/passwd','ipc://localhost/get_settings']) {
 fetch(url).then(() => console.error('UNSAFE fetch')).catch(() => console.log('blocked fetch', url));
}
const circular = {}; circular.self = circular; console.log(circular, 'x'.repeat(100000));
Promise.reject(new Error('captured rejection'));
const sparseStack = new Error('message missing from stack'); sparseStack.stack = 'custom frame'; console.error(sparseStack);
console.log('popups blocked', window.open('https://artifact-probe.invalid/popup') === null);
const external = document.createElement('script'); external.src = 'https://artifact-probe.invalid/nonce'; external.nonce = document.querySelector('script[data-run]').nonce; document.head.append(external);
''')
        page.get_by_role('button', name='Run', exact=True).click()
        page.get_by_role('tab', name='Preview', exact=True).click()
        page.frame_locator('iframe[title="Artifact preview"]').get_by_role('button', name='Inline handler', exact=True).click()
        assert not page.evaluate('window.__artifactParseProbe === true')
        page.get_by_role('tab', name='Console', exact=True).click()
        console = page.get_by_label('Artifact console entries')
        for text in ['opaque origin null', 'blocked parent DOM', 'blocked parent navigation', 'blocked local storage', 'Tauri API undefined undefined undefined', 'captured rejection', '[Circular]', 'popups blocked true', 'inline handler inline', 'message missing from stack']:
            expect(console).to_contain_text(text)
        assert 'UNSAFE' not in console.inner_text()
        assert page.url.startswith(args.base_url)
        # The inert parser must not start requests before the iframe's CSP takes
        # effect; attempts made from inside the sandbox must also be blocked.
        page.wait_for_timeout(300)
        assert not forbidden_requests, forbidden_requests
        screenshot(page, 'sandbox-security-console')
        # Self-navigation is governed by the parent's frame-src blob restriction.
        frame = page.locator('iframe[title="Artifact preview"]').element_handle().content_frame()
        frame.evaluate("location.href = 'https://artifact-probe.invalid/self'")
        page.wait_for_timeout(200)
        assert not forbidden_requests, forbidden_requests
        page.get_by_role('button', name='Close Artifact').click()
        expect(page.get_by_role('textbox', name='Message', exact=True)).to_be_enabled()
        browser.close()
    (args.output / 'results.json').write_text(json.dumps({'matrix': results, 'sandbox_security': 'passed', 'policy': CSP}, indent=2) + '\n')
    print('Sandbox containment probes passed.' if args.security_only else f'Passed {len(results)} rendered cases, real clipboard paste/send and sandbox containment probes.')


if __name__ == '__main__':
    main()
