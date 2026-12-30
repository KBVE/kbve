// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { webmasterService } from './serviceWebmaster';

const FORM = `
	<input id="webmaster-domain" />
	<span data-webmaster-status="valid" hidden></span>
	<span data-webmaster-status="invalid" hidden></span>
	<p data-webmaster-hint hidden><code data-webmaster-hint-value></code></p>
	<a data-webmaster-tool="x" data-url-tpl="https://t.example/{D}"
		data-disabled="true" aria-disabled="true" tabindex="-1"></a>
`;

describe('bindDomainField', () => {
	let unbind: () => void;

	beforeEach(() => {
		document.body.innerHTML = FORM;
		webmasterService.setDomain('');
		webmasterService.clearHistory();
	});
	afterEach(() => unbind?.());

	const input = () =>
		document.getElementById('webmaster-domain') as HTMLInputElement;
	const q = (s: string) => document.querySelector<HTMLElement>(s)!;

	it('keeps what was typed before hydration', () => {
		input().value = 'kbve.com';
		unbind = webmasterService.bindDomainField();
		expect(webmasterService.$domain.get()).toBe('kbve.com');
		expect(input().value).toBe('kbve.com');
		expect(q('[data-webmaster-status="valid"]').hidden).toBe(false);
	});

	it('flags an invalid domain and shows the normalized hint', () => {
		unbind = webmasterService.bindDomainField();
		input().value = 'https://www.kbve.com/path';
		input().dispatchEvent(new Event('input'));
		expect(q('[data-webmaster-status="valid"]').hidden).toBe(false);
		expect(q('[data-webmaster-hint]').hidden).toBe(false);
		expect(q('[data-webmaster-hint-value]').textContent).toBe('kbve.com');

		input().value = 'nope';
		input().dispatchEvent(new Event('input'));
		expect(q('[data-webmaster-status="invalid"]').hidden).toBe(false);
		expect(q('[data-webmaster-status="valid"]').hidden).toBe(true);
	});

	it('commits history on Enter and writes a chip selection into the input', () => {
		unbind = webmasterService.bindDomainField();
		input().value = 'kbve.com';
		input().dispatchEvent(new Event('input'));
		input().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }));
		expect(webmasterService.$history.get()).toEqual(['kbve.com']);

		webmasterService.setDomain('example.org');
		expect(input().value).toBe('example.org');
	});

	it('enables tool links once the domain is valid', () => {
		unbind = webmasterService.bindDomainField();
		const unbindTools = webmasterService.bindToolButtons();
		input().value = 'kbve.com';
		input().dispatchEvent(new Event('input'));
		const a = q('[data-webmaster-tool]');
		expect(a.getAttribute('href')).toBe('https://t.example/kbve.com');
		expect(a.dataset.disabled).toBe('false');
		unbindTools();
	});
});
