// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const LOT = '01a2a767-d9cd-7c21-8121-32a6d10537ce';
const OWNED = {
	lot_id: LOT,
	...Object.fromEntries(['chunk', 'block'].flatMap((k) => ['x_min', 'x_max', 'z_min', 'z_max'].map((e) => [`${k}_${e}`, 0]))),
	chunk_area: 1,
	anchor_y: 64,
	state: 2,
	price_credits: 500,
	price_khash: 0,
};
const sent: Record<string, unknown>[] = [];
let answer: () => Response | Promise<Response>;
let user = 'u1';
let vacant: () => unknown[] = () => [];

vi.mock('@kbve/astro', () => ({
	getAccessToken: async () => 'jwt',
	useSession: () => ({ ready: true, authenticated: true, userId: user }),
}));

const lost = () => Promise.reject(new TypeError('Failed to fetch'));
const done = () => Response.json({ build_id: '01a2a767-da02-7b21-9f55-1a80cd26a439' });
const refused = () => Response.json({ error: 'insufficient_funds', message: 'Not enough credits' }, { status: 400 });

async function press() {
	fireEvent.click(await screen.findByRole('button', { name: 'Demolish' }));
}

beforeEach(async () => {
	sent.length = 0;
	vacant = () => [];
	sessionStorage.clear();
	vi.resetModules();
	vi.stubGlobal('confirm', () => true);
	vi.stubGlobal('fetch', async (path: string, init?: RequestInit) => {
		if (init?.method === 'POST') {
			sent.push(JSON.parse(init.body as string));
			return answer();
		}
		if (path.endsWith('/builds-open')) return Response.json({ open: true });
		return Response.json(path.includes('/me/active') ? [OWNED] : path.includes('/vacant') ? vacant() : []);
	});
});
afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
});

async function open() {
	const { MCLotsShell } = await import('./MCLotsShell');
	render(<MCLotsShell />);
	fireEvent.click(await screen.findByRole('tab', { name: 'My lots' }));
}

it('sends the same key again after a lost answer, and a new one once it was answered', async () => {
	answer = lost;
	await open();
	await press();
	await screen.findByText(/may have gone through/);
	answer = done;
	await press();
	await screen.findByText(/Demolish queued/);
	await press();
	await waitFor(() => expect(sent).toHaveLength(3));
	const [first, again, next] = sent.map((b) => b.idempotency_key);
	expect(again).toBe(first);
	expect(next).not.toBe(first);
});

it('keeps the key over a reload, but not for another account', async () => {
	answer = lost;
	await open();
	await press();
	await screen.findByText(/may have gone through/);
	for (const who of ['u1', 'u2']) {
		cleanup();
		vi.resetModules();
		user = who;
		await open();
		await press();
		await screen.findByText(/may have gone through/);
	}
	user = 'u1';
	const [first, reloaded, other] = sent.map((b) => b.idempotency_key);
	expect(reloaded).toBe(first);
	expect(other).not.toBe(first);
});

it('says why an order was refused', async () => {
	answer = refused;
	await open();
	await press();
	await screen.findByText('Not enough credits');
	expect(screen.queryByText(/may have gone through/)).toBeNull();
});

it('shows the new price of a lot and buys at it only when pressed again', async () => {
	vacant = () => [{ ...OWNED, state: undefined, price_khash: 40 }];
	answer = () =>
		Response.json(
			{ error: 'price_changed', message: 'not the price you were shown', price_credits: 1600, price_khash: 0 },
			{ status: 422 },
		);
	const { MCLotsShell } = await import('./MCLotsShell');
	render(<MCLotsShell />);
	await screen.findByText('500 credits + 40 khash');
	fireEvent.click(screen.getByRole('button', { name: 'Buy' }));
	await screen.findByText(/nothing was charged\. It is 1,600 credits now/);
	await screen.findByText('1,600 credits');
	expect(sent).toHaveLength(1);
	answer = () => Response.json({ purchase_id: 'p1' });
	fireEvent.click(await screen.findByRole('button', { name: 'Buy' }));
	await screen.findByText(/^Purchased/);
	expect(sent.map((b) => [b.expected_credits, b.expected_khash])).toEqual([
		[500, 40],
		[1600, 0],
	]);
	expect(sent[1].idempotency_key).not.toBe(sent[0].idempotency_key);
});

it.each([true, false])('offers a build only while builds are open: %s', async (isOpen) => {
	vi.stubGlobal('fetch', async (path: string) => {
		if (path.endsWith('/builds-open')) return Response.json({ open: isOpen });
		return Response.json(path.includes('/me/active') ? [{ ...OWNED, state: 1 }] : []);
	});
	await open();
	const build = await screen.findByRole('button', { name: 'Build' });
	await waitFor(() => expect(build.hasAttribute('disabled')).toBe(!isOpen));
	expect(screen.queryAllByText(/Builds are not open yet/)).toHaveLength(isOpen ? 0 : 1);
});
