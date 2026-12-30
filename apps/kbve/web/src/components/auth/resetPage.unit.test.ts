// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it, vi } from 'vitest';
import { bindReset } from './resetPage';

const read = (path: string) => readFileSync(join(__dirname, path), 'utf8');

const page = (results: string[], hash = '#token_hash=abc') => {
	document.body.innerHTML = `
		<div data-reset>
			<form data-reset-part="form" hidden>
				<input name="password" /><input name="confirm" />
				<div data-reset-error hidden></div>
				<button type="submit"></button>
			</form>
			<p data-reset-part="done" hidden><a data-reset-login></a></p>
			<p data-reset-part="dead" hidden><a data-reset-again></a></p>
		</div>`;
	const root = document.querySelector<HTMLElement>('[data-reset]')!;
	const set = vi.fn(async () => results.shift() as never);
	const open = vi.fn(async () => set);
	bindReset(root, { hash, search: '?from=herbmail', open });
	const $ = <T extends HTMLElement>(s: string) => root.querySelector<T>(s)!;
	return {
		open,
		$,
		shown: () =>
			$<HTMLElement>('[data-reset-part]:not([hidden])').dataset.resetPart,
		error: () => $('[data-reset-error]').textContent,
		send: async (password: string, confirm = password) => {
			$<HTMLInputElement>('[name=password]').value = password;
			$<HTMLInputElement>('[name=confirm]').value = confirm;
			$('form').dispatchEvent(new Event('submit', { cancelable: true }));
			await new Promise((r) => setTimeout(r));
		},
	};
};

describe('the reset page', () => {
	it('sets the password and leads back to the site', async () => {
		const p = page(['done']);
		await p.send('new-password');
		expect(p.shown()).toBe('done');
		expect(p.$<HTMLAnchorElement>('[data-reset-login]').href).toBe(
			'https://herbmail.com/login/',
		);
		expect(p.$<HTMLInputElement>('[name=password]').value).toBe('');
	});

	it('spends nothing on a short or mismatched password', async () => {
		const p = page([]);
		await p.send('short');
		expect(p.error()).toMatch(/at least 8/);
		await p.send('new-password', 'other-password');
		expect(p.error()).toMatch(/do not match/);
		expect(p.open).not.toHaveBeenCalled();
	});

	it.each([
		['weak', /too weak/],
		['same', /have now/],
		['busy', /Too many/],
		['offline', /could not reach/],
		['failed', /not changed/],
	])('%s: says so and lets the person try again on one link', async (result, text) => {
		const p = page([result, 'done']);
		await p.send('new-password');
		expect(p.error()).toMatch(text);
		await p.send('newer-password');
		expect(p.shown()).toBe('done');
		expect(p.open).toHaveBeenCalledOnce();
	});

	it('offers a new link when this one is used, expired or missing', async () => {
		const used = page(['dead']);
		await used.send('new-password');
		expect(used.shown()).toBe('dead');
		const missing = page([], '');
		expect(missing.shown()).toBe('dead');
		expect(missing.$<HTMLAnchorElement>('[data-reset-again]').href).toBe(
			'https://kbve.com/auth/forgot/?from=herbmail',
		);
	});
});

describe('the confirmation mail', () => {
	it('warns before its link, and leads to a new password after it', () => {
		const mail = read('../../../public/auth/mail/confirmation.html');
		const at = (text: string) => {
			expect(mail).toContain(text);
			return mail.indexOf(text);
		};
		expect(at('only if you chose the account')).toBeLessThan(
			at('{{ .SiteURL }}/auth/confirm/'),
		);
		expect(at('{{ .SiteURL }}/auth/forgot/')).toBeGreaterThan(
			at('{{ .SiteURL }}/auth/confirm/'),
		);
	});
});

describe('where the token travels', () => {
	it('is in the fragment of the mailed link, which no server or referrer sees', () => {
		const mail = read('../../../public/auth/mail/recovery.html');
		const href = /href="([^"]+)"/.exec(mail)![1];
		expect(href.indexOf('#')).toBeGreaterThan(0);
		expect(href.indexOf('TokenHash')).toBeGreaterThan(href.indexOf('#'));
	});

	it('leaves the address bar before the rest of the page is read', () => {
		const src = read('./AstroResetPassword.astro');
		expect(src.indexOf('history.replaceState')).toBeGreaterThan(0);
		expect(src.indexOf('history.replaceState')).toBeLessThan(
			src.indexOf('new-link__frame'),
		);
	});
});
