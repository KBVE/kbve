// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { $auth, AuthFlags, AuthPresets } from '@kbve/droid/state/auth';
import { $authError, $sheet, bindNavProfile } from './navProfile';

const TRIGGER = `
	<div class="knav__profile">
		<button id="knav-profile-trigger" aria-expanded="false" data-auth-tone="loading">
			<span id="knav-profile-avatar"><svg></svg></span>
			<span id="knav-profile-name">Guest</span>
		</button>
	</div>`;

const flush = async () => {
	await Promise.resolve();
	await vi.advanceTimersByTimeAsync(200);
};

describe('bindNavProfile', () => {
	let root: HTMLElement;
	let load: ReturnType<typeof vi.fn<() => Promise<void>>>;
	let navigate: ReturnType<typeof vi.fn<(href: string) => void>>;
	let unbind: () => void;

	beforeEach(() => {
		vi.useFakeTimers();
		localStorage.clear();
		document.body.innerHTML = TRIGGER;
		root = document.querySelector('.knav__profile')!;
		load = vi.fn<() => Promise<void>>(() => Promise.resolve());
		$authError.set(null);
		$auth.set({
			tone: 'loading',
			flags: 0,
			name: '',
			id: '',
		} as never);
		navigate = vi.fn<(href: string) => void>();
		unbind = bindNavProfile(root, load, navigate);
	});

	afterEach(() => {
		unbind();
		vi.useRealTimers();
		delete document.documentElement.dataset.authTone;
	});

	const name = () => root.querySelector('#knav-profile-name')!.textContent;
	const btn = () => root.querySelector('#knav-profile-trigger')!;

	it('keeps the first paint while auth is loading', async () => {
		await flush();
		expect(name()).toBe('Guest');
		expect(btn().getAttribute('data-auth-tone')).toBe('loading');
		expect(load).not.toHaveBeenCalled();
	});

	it('patches a signed-in name and remembers it for the next page', async () => {
		$auth.set({
			tone: 'auth',
			flags: AuthPresets.GUEST,
			name: 'Ada',
			username: 'ada',
			id: 'u1',
		} as never);
		await flush();
		expect(name()).toBe('@ada');
		expect(document.documentElement.dataset.authTone).toBe('auth');
		expect(JSON.parse(localStorage.getItem('kbve:nav:me')!)).toMatchObject({
			id: 'u1',
			name: '@ada',
		});
	});

	it('marks a staff account on <html>', async () => {
		$auth.set({
			tone: 'auth',
			flags: AuthFlags.STAFF,
			name: 'Root',
			username: 'root',
			id: 'u2',
		} as never);
		await flush();
		expect(document.documentElement.dataset.authTone).toBe('staff');
	});

	it('reads a timed-out boot as a guest', async () => {
		$authError.set('Auth timed out');
		await flush();
		expect(btn().getAttribute('data-auth-tone')).toBe('anon');
	});

	it('opens the sheet on click and loads it then, not before', async () => {
		expect(load).not.toHaveBeenCalled();
		(btn() as HTMLElement).click();
		expect($sheet.get()).toBe('account');
		expect(btn().getAttribute('aria-expanded')).toBe('true');
		expect(load).toHaveBeenCalled();
		$sheet.set('closed');
		expect(btn().getAttribute('aria-expanded')).toBe('false');
	});

	it('closes the sheet and sends a guest to sign in when it fails to load', async () => {
		const error = vi.spyOn(console, 'error').mockImplementation(() => {});
		$auth.set({ tone: 'anon', flags: 0, name: '', id: '' } as never);
		load.mockRejectedValue(new Error('chunk blocked'));
		(btn() as HTMLElement).click();
		await flush();
		expect($sheet.get()).toBe('closed');
		expect(btn().getAttribute('aria-expanded')).toBe('false');
		expect(btn().getAttribute('title')).toMatch(/failed to load/);
		expect(navigate).toHaveBeenCalledWith('/login/');
		expect(error).toHaveBeenCalled();
		error.mockRestore();
	});

	it('keeps an unresolved session on the page when the sheet fails to load', async () => {
		const error = vi.spyOn(console, 'error').mockImplementation(() => {});
		load.mockRejectedValue(new Error('chunk blocked'));
		(btn() as HTMLElement).click();
		await flush();
		expect($sheet.get()).toBe('closed');
		expect(btn().getAttribute('aria-expanded')).toBe('false');
		expect(btn().getAttribute('title')).toMatch(/failed to load/);
		expect(navigate).not.toHaveBeenCalled();
		error.mockRestore();
	});

	it('keeps a signed-in reader on the page when the sheet fails to load', async () => {
		const error = vi.spyOn(console, 'error').mockImplementation(() => {});
		$auth.set({
			tone: 'auth',
			flags: AuthPresets.GUEST,
			name: 'Ada',
			username: 'ada',
			id: 'u1',
		} as never);
		load.mockRejectedValue(new Error('chunk blocked'));
		(btn() as HTMLElement).click();
		await flush();
		expect($sheet.get()).toBe('closed');
		expect(btn().getAttribute('title')).toMatch(/failed to load/);
		expect(navigate).not.toHaveBeenCalled();
		load.mockResolvedValue(undefined);
		(btn() as HTMLElement).click();
		await flush();
		expect($sheet.get()).toBe('account');
		expect(btn().hasAttribute('title')).toBe(false);
		error.mockRestore();
	});

	it('closes the sheet when the page goes', () => {
		$sheet.set('account');
		unbind();
		expect($sheet.get()).toBe('closed');
		unbind = () => {};
	});
});
