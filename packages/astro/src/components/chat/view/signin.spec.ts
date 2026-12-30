import { beforeEach, expect, it, vi } from 'vitest';

const session = (name: string) => ({
	access_token: `h.${btoa(JSON.stringify({ kbve_username: name }))}.s`,
});

beforeEach(() => {
	vi.resetModules();
	vi.spyOn(console, 'error').mockImplementation(() => {});
	vi.stubGlobal('matchMedia', () => ({
		matches: true,
		addEventListener() {},
	}));
	localStorage.clear();
});

async function room(host: {
	boot: () => Promise<void>;
	getSession?: () => Promise<unknown>;
	signIn?: (provider: string) => Promise<unknown>;
}) {
	const { chatRoomMarkup } = await import('./markup');
	const { registerChatHost } = await import('../registry');
	const { mountChatRoom } = await import('./room');
	document.body.innerHTML = chatRoomMarkup('wss://chat.test/ws');
	const root = document.getElementById('kbve-chat-root')!;
	mountChatRoom(root);
	const signIn = vi.fn(host.signIn ?? (async () => ({})));
	registerChatHost({
		boot: host.boot,
		authBridge: {
			getSession: host.getSession ?? (async () => null),
			signInWithOAuth: signIn,
		} as never,
	});
	const hook = (name: string) =>
		root.querySelector<HTMLElement>(`[data-chat="${name}"]`)!;
	const github = root.querySelector<HTMLButtonElement>(
		'[data-provider="github"]',
	)!;
	return { root, hook, github, signIn };
}

it('signs in while the workers have not answered', async () => {
	const { github, signIn } = await room({ boot: () => new Promise(() => {}) });
	expect(github.disabled).toBe(false);
	github.click();
	await vi.waitFor(() => expect(signIn).toHaveBeenCalledWith('github'));
});

it('signs in after the workers failed', async () => {
	const { root, hook, github, signIn } = await room({
		boot: async () => {
			throw new Error('Worker init timed out');
		},
	});
	await vi.waitFor(() =>
		expect(hook('signin-text').textContent).toContain('still sign in'),
	);
	expect(root.dataset.auth).toBe('anon');
	github.click();
	await vi.waitFor(() => expect(signIn).toHaveBeenCalledWith('github'));
});

it('says so when sign-in fails, and gives the button back', async () => {
	const { hook, github } = await room({
		boot: async () => {},
		signIn: async () => {
			throw new Error('offline');
		},
	});
	github.click();
	await vi.waitFor(() =>
		expect(hook('signin-text').textContent).toContain('did not start'),
	);
	expect(github.disabled).toBe(false);
});

it('unlocks a button left redirecting when Back restores the page', async () => {
	const { github } = await room({ boot: async () => {} });
	github.click();
	expect(github.disabled).toBe(true);
	window.dispatchEvent(
		Object.assign(new Event('pageshow'), { persisted: true }),
	);
	expect(github.disabled).toBe(false);
});

it('keeps a signed-in reader signed in when the workers fail, and offers a reload', async () => {
	const { root, hook } = await room({
		boot: async () => {
			throw new Error('Worker init timed out');
		},
		getSession: async () => session('tester'),
	});
	await vi.waitFor(() => expect(hook('banner').hidden).toBe(false));
	expect(root.dataset.auth).toBe('auth');
	expect(hook('banner-btn').textContent).toBe('Reload');
});
