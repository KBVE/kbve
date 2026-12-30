// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it, vi } from 'vitest';
import { bindConfirm } from './confirmPage';

const read = (path: string) => readFileSync(join(__dirname, path), 'utf8');

const open = (hash: string) => {
	document.body.innerHTML = `
		<div data-confirm>
			<div data-confirm-part="ask" hidden>
				<button type="button"></button><a data-confirm-forgot></a>
			</div>
			<p data-confirm-part="none" hidden><a data-confirm-again></a></p>
		</div>`;
	const root = document.querySelector<HTMLElement>('[data-confirm]')!;
	const go = vi.fn();
	bindConfirm(root, { hash, supabaseUrl: 'https://auth.test', go });
	return {
		go,
		button: root.querySelector('button')!,
		shown: root.querySelector<HTMLElement>('[data-confirm-part]:not([hidden])')!
			.dataset.confirmPart,
		href: (name: string) =>
			root.querySelector<HTMLAnchorElement>(`[data-confirm-${name}]`)!.href,
	};
};

const MAILED = `#token_hash=abc&to=${encodeURIComponent('https://jobs.kbve.com/login?a=1&b=2')}`;

describe('the confirm page', () => {
	it('spends nothing until the click, then goes to GoTrue once', () => {
		const p = open(MAILED);
		expect(p.shown).toBe('ask');
		expect(p.go).not.toHaveBeenCalled();
		p.button.click();
		p.button.click();
		expect(p.go).toHaveBeenCalledOnce();
		const url = new URL(p.go.mock.calls[0][0]);
		expect(url.origin + url.pathname).toBe('https://auth.test/auth/v1/verify');
		expect(Object.fromEntries(url.searchParams)).toEqual({
			token: 'abc',
			type: 'signup',
			redirect_to: 'https://jobs.kbve.com/login?a=1&b=2',
		});
	});

	it('offers a new password on the site the person came from', () => {
		expect(open(MAILED).href('forgot')).toBe(
			'https://kbve.com/auth/forgot/?from=jobs',
		);
	});

	it.each(['', '#to=https%3A%2F%2Fherbmail.com%2Fauth%2Fcallback'])(
		'asks for the mailed link when opened with "%s"',
		(hash) => expect(open(hash).shown).toBe('none'),
	);
});

describe('the mailed link', () => {
	const mail = read('../../../public/auth/mail/confirmation.html');

	it('opens the page with the token in the fragment, and nothing that spends it', () => {
		const href = /href="([^"]+)"/.exec(mail)![1];
		expect(href.split('#')[0]).toBe('{{ .SiteURL }}/auth/confirm/');
		expect(href.split('#')[1]).toContain('{{ .TokenHash }}');
		expect(mail).not.toContain('ConfirmationURL');
	});

	it('has its token out of the address bar before the rest of the page is read', () => {
		const src = read('./AstroConfirmEmail.astro');
		expect(src.indexOf('history.replaceState')).toBeGreaterThan(0);
		expect(src.indexOf('history.replaceState')).toBeLessThan(
			src.indexOf('new-link__frame'),
		);
	});
});
