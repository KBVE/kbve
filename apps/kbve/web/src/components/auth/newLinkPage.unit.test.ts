// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import source from './AstroNewLink.astro?raw';
import { bindNewLink, type NewLinkDeps } from './newLinkPage';

const page = async (over: Partial<NewLinkDeps> = {}, search = '') => {
	document.body.innerHTML = `
		<div data-new-link>
			<form>
				<a data-new-link-login></a>
				<a data-new-link-forgot></a>
				<input name="email" />
				<div data-new-link-captcha></div>
				<div data-new-link-error hidden></div>
				<button type="submit" disabled></button>
			</form>
			<div data-new-link-asked hidden></div>
		</div>`;
	const root = document.querySelector<HTMLElement>('[data-new-link]')!;
	const $ = <T extends HTMLElement>(s: string) => root.querySelector<T>(s)!;
	let solve: (t: string | null) => void = () => {};
	const reset = vi.fn();
	const request = vi.fn().mockResolvedValue('asked');
	bindNewLink(root, {
		search,
		mountCaptcha: async (_, onToken) => {
			solve = onToken;
			return reset;
		},
		request,
		...over,
	});
	await Promise.resolve();
	return {
		request,
		reset,
		solve: (t: string | null) => solve(t),
		login: () => $<HTMLAnchorElement>('[data-new-link-login]').href,
		forgot: () => $<HTMLAnchorElement>('[data-new-link-forgot]').href,
		error: () => $('[data-new-link-error]').textContent,
		asked: () => !$('[data-new-link-asked]').hidden,
		send: async (email = 'a@example.test') => {
			$<HTMLInputElement>('input').value = email;
			$('form').dispatchEvent(new Event('submit', { cancelable: true }));
			await new Promise((r) => setTimeout(r));
		},
	};
};

beforeEach(() => vi.restoreAllMocks());

describe('the new-link page', () => {
	it('waits for its script', async () => {
		expect(source).toMatch(/<form [^>]*method="post"/);
		expect(source).toMatch(/<button type="submit"[^>]* disabled>/);
		await page();
		expect(document.querySelector('button')!.disabled).toBe(false);
	});

	it('asks for the site the person came from, then shows one answer', async () => {
		const p = await page({}, '?from=jobs');
		p.solve('solved');
		await p.send();
		expect(p.request).toHaveBeenCalledWith({
			email: 'a@example.test',
			captchaToken: 'solved',
			site: 'jobs',
		});
		expect(p.asked()).toBe(true);
		expect(p.login()).toBe('https://jobs.kbve.com/login');
		expect(p.forgot()).toBe('https://kbve.com/auth/forgot/?from=jobs');
	});

	it('asks nothing without an address or a solved captcha', async () => {
		const p = await page();
		await p.send('nope');
		expect(p.error()).toMatch(/valid email/);
		await p.send();
		expect(p.error()).toMatch(/captcha/);
		p.solve('solved');
		p.solve(null);
		await p.send();
		expect(p.request).not.toHaveBeenCalled();
	});

	it.each([
		['captcha', /captcha expired/],
		['email', /valid email/],
		['busy', /Too many/],
		['offline', /could not reach/],
	])('refused with %s: says so and wants a fresh captcha', async (result, text) => {
		const p = await page({ request: vi.fn().mockResolvedValue(result) });
		p.solve('solved');
		await p.send();
		expect(p.error()).toMatch(text);
		expect(p.asked()).toBe(false);
		expect(p.reset).toHaveBeenCalledOnce();
		await p.send();
		expect(p.error()).toMatch(/Solve the captcha/);
	});

	it('says when the captcha cannot load', async () => {
		const p = await page({ mountCaptcha: () => Promise.reject(new Error('x')) });
		await Promise.resolve();
		expect(p.error()).toMatch(/could not load/);
	});
});
