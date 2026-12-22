"""Offline Chromium: Office selection/preview and local tool provenance.

uv run --with playwright python tests/office-attachments-qa.py
"""
import argparse
import json
from pathlib import Path
from playwright.sync_api import expect, sync_playwright


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base-url', default='http://127.0.0.1:1420')
    parser.add_argument('--output', type=Path, default=Path('.internal/test-results/office-attachments'))
    parser.add_argument('--chromium', default='/usr/bin/google-chrome')
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    results = []
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=args.chromium, headless=True, args=['--no-sandbox'])
        for theme in ['light', 'dark']:
            for width in [1440, 700, 390, 320]:
                print(f'{theme}: {width}px', flush=True)
                page = browser.new_page(viewport={'width': width, 'height': 900}, timezone_id='America/Sao_Paulo')
                errors = []
                page.on('pageerror', lambda error: errors.append(str(error)))
                page.goto(f'{args.base_url}/tests/qa.html?count=2&batch=b&theme={theme}')
                page.get_by_role('textbox', name='Message', exact=True).wait_for()
                page.evaluate('document.fonts.ready')
                expect(page.get_by_role('button', name='Tools', exact=True)).to_have_count(0)
                for name in ['report.docx', 'survey.xlsx', 'deck.pptx']:
                    page.get_by_role('button', name=f'Preview {name}', exact=True).click()
                    dialog = page.get_by_role('dialog', name=name)
                    expect(dialog.get_by_text('Preview shortened', exact=False)).to_be_visible()
                    dialog.get_by_role('button', name='Raw text', exact=True).click()
                    expect(dialog.locator('.raw-preview')).to_contain_text('<script>inert</script>')
                    assert dialog.locator('.raw-preview').evaluate('el=>el.textContent.length') == 65_536
                    assert dialog.locator('script').count() == 0
                    bounds = dialog.bounding_box()
                    assert bounds['x'] >= 0 and bounds['x']+bounds['width'] <= width
                    assert bounds['y'] >= 0 and bounds['y']+bounds['height'] <= 900
                    page.screenshot(path=str(args.output / f'{theme}-{width}-{name}.png'))
                    page.keyboard.press('Escape')
                    expect(dialog).to_have_count(0)
                page.locator('.message.assistant').hover()
                page.get_by_role('button', name='Request details', exact=True).click()
                details = page.get_by_role('region', name='Request details', exact=True)
                details.locator('summary').click()
                expect(details.locator('pre').first).to_contain_text('<script>inert</script>')
                assert details.locator('script').count() == 0
                for pre in details.locator('pre').all():
                    assert pre.evaluate('el=>el.clientHeight<=256')
                assert page.evaluate('document.documentElement.scrollWidth') <= width
                page.screenshot(path=str(args.output / f'{theme}-{width}-tools.png'))
                picker = page.get_by_label('Choose attachments', exact=True)
                picker.set_input_files([{'name': 'source.PY', 'mimeType': 'text/x-python', 'buffer': b'print("inert")'}, {'name': 'new.xlsx', 'mimeType': 'application/octet-stream', 'buffer': b'fixture-only'}])
                draft = page.get_by_label('Draft attachments', exact=True)
                expect(draft.get_by_text('source.PY', exact=True)).to_be_visible()
                expect(draft.get_by_text('new.xlsx', exact=True)).to_be_visible()
                assert page.evaluate('document.documentElement.scrollWidth') <= width
                assert not errors, errors
                results.append({'theme': theme, 'width': width, 'javascriptErrors': errors})
                page.close()
        browser.close()
    (args.output / 'results.json').write_text(json.dumps(results, indent=2)+'\n')


if __name__ == '__main__':
    main()
