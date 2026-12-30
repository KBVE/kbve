import {
	test as base,
	expect,
	type Browser,
	type Page,
} from '@playwright/test';
import { FakeHost } from './vibeshine-host';

const PAGE = '/dashboard/vm/win-2-gmktec/';

const A_SETTINGS = {
	resolution: '1080p',
	fps: 60,
	bitrateKbps: 20000,
	codec: 'h264',
};
const B_SETTINGS = {
	resolution: '720p',
	fps: 30,
	bitrateKbps: 5000,
	codec: 'h264',
};
const A_SHAPE = {
	width: 1920,
	height: 1080,
	fps: 60,
	bitrate_kbps: 20000,
	codec: 'h264',
};

// Longer than the player's drop grace plus its first retry, so a viewer that was kicked has shown it.
const SETTLE_MS = 6_000;

base.use({
	launchOptions: {
		args: [
			// Nothing off this machine resolves, for the workers that routes cannot see too.
			'--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1',
			// The two ends are in one browser: real addresses, with no mDNS to wait on.
			'--disable-features=WebRtcHideLocalIpsWithMdns',
			'--allow-loopback-in-peer-connection',
		],
	},
});

const test = base.extend<{ host: FakeHost }>({
	host: async ({ browser, baseURL }, use) => {
		if (!baseURL) throw new Error('no baseURL');
		const host = new FakeHost(browser, new URL(baseURL).origin);
		await use(host);
		await host.close();
	},
});

test.describe.configure({ timeout: 180_000 });

async function openViewer(
	browser: Browser,
	host: FakeHost,
	name: string,
	settings: typeof A_SETTINGS,
): Promise<Page> {
	const context = await browser.newContext({ serviceWorkers: 'block' });
	await host.serve(context, name);
	await context.addInitScript(
		({ name, settings }) => {
			// With no workers supabase-js runs in the page and reads the session below; no sign-in call is made.
			Reflect.deleteProperty(window, 'SharedWorker');
			Reflect.deleteProperty(window, 'Worker');
			const exp = Math.floor(Date.now() / 1000) + 86_400;
			const part = (o: unknown) =>
				btoa(JSON.stringify(o)).replace(/=+$/, '');
			localStorage.setItem(
				'sb-supabase-auth-token',
				JSON.stringify({
					access_token: `${part({ alg: 'none' })}.${part({ sub: name, exp })}.e2e`,
					refresh_token: 'e2e',
					token_type: 'bearer',
					expires_in: 86_400,
					expires_at: exp,
					user: { id: name, email: `${name}@example.test` },
				}),
			);
			localStorage.setItem('sb-auth-migrated', 'true');
			localStorage.setItem(
				'vibeshine.settings',
				JSON.stringify(settings),
			);
		},
		{ name, settings },
	);
	const page = await context.newPage();
	await page.goto(PAGE);
	return page;
}

const play = (page: Page) =>
	page.getByRole('button', { name: /^(Play |Join stream)/ });
const disconnect = (page: Page) =>
	page.getByRole('button', { name: 'Disconnect' });

const frames = (page: Page) =>
	page
		.locator('.vibeshine-player__video')
		.evaluate(
			(v: HTMLVideoElement) =>
				v.getVideoPlaybackQuality().totalVideoFrames,
		);

/** New frames are being shown, not a picture left over from a dead stream. */
async function expectStreaming(page: Page, who: string): Promise<void> {
	await expect(disconnect(page), `${who} is streaming`).toBeVisible({
		timeout: 40_000,
	});
	await expect(
		page.locator('.vibeshine-player__overlay'),
		`${who} has no status over the picture`,
	).toBeHidden({ timeout: 40_000 });
	const before = await frames(page);
	await expect
		.poll(() => frames(page), {
			message: `${who} keeps getting frames`,
			timeout: 15_000,
		})
		.toBeGreaterThan(before + 5);
}

async function start(page: Page, who: string): Promise<void> {
	await expect(play(page)).toBeEnabled({ timeout: 60_000 });
	await play(page).click();
	await expectStreaming(page, who);
}

function expectOwnDeletesOnly(host: FakeHost): void {
	expect(
		host.deletes.filter((d) => d.by !== d.owner),
		'sessions deleted by a viewer that did not create them',
	).toEqual([]);
}

/** Both play, B having joined A; nothing has been dropped or refused. */
async function bothStreaming(
	browser: Browser,
	host: FakeHost,
): Promise<{ a: Page; b: Page }> {
	const a = await openViewer(browser, host, 'A', A_SETTINGS);
	const b = await openViewer(browser, host, 'B', B_SETTINGS);
	await expect(b.getByLabel('Resolution')).toHaveValue(B_SETTINGS.resolution);
	await start(a, 'A');
	await start(b, 'B');
	expectOwnDeletesOnly(host);
	return { a, b };
}

test('a second viewer with other settings joins, and neither drops', async ({
	browser,
	host,
}) => {
	const { a, b } = await bothStreaming(browser, host);
	await a.waitForTimeout(SETTLE_MS);
	expectOwnDeletesOnly(host);
	await expectStreaming(a, 'A');
	await expectStreaming(b, 'B');

	expect(host.deletes, 'sessions deleted').toEqual([]);
	expect(host.createdBy('A'), 'A connected once').toHaveLength(1);
	expect(host.createdBy('B'), 'B connected once').toHaveLength(1);
	expect(host.of('B')[0].shape, "B took A's settings").toEqual(A_SHAPE);
	expect(host.refused, 'creates the host refused').toEqual([]);
});

test('a viewer leaves and rejoins while the first stays up', async ({
	browser,
	host,
}) => {
	const { a, b } = await bothStreaming(browser, host);
	const [aSession] = host.createdBy('A');

	await disconnect(b).click();
	await expect.poll(() => host.of('B').length).toBe(0);
	expectOwnDeletesOnly(host);
	await expectStreaming(a, 'A alone');

	await start(b, 'B again');
	await a.waitForTimeout(SETTLE_MS);
	expectOwnDeletesOnly(host);
	await expectStreaming(a, 'A');
	await expectStreaming(b, 'B');

	expect(host.createdBy('A'), 'A connected once').toEqual([aSession]);
	expect(host.createdBy('B'), 'B connected twice').toHaveLength(2);
	expect(host.of('A').map((s) => s.id)).toEqual([aSession]);
});

test('a viewer whose connection drops comes back without removing the other', async ({
	browser,
	host,
}) => {
	const { a, b } = await bothStreaming(browser, host);
	const [aSession] = host.createdBy('A');
	const [bSession] = host.createdBy('B');

	await host.cut(aSession);
	await expect
		.poll(() => host.createdBy('A').length, {
			message: 'A reconnects',
			timeout: 60_000,
		})
		.toBe(2);
	await expectStreaming(a, 'A again');
	await a.waitForTimeout(SETTLE_MS);
	expectOwnDeletesOnly(host);
	await expectStreaming(a, 'A');
	await expectStreaming(b, 'B');

	expect(host.createdBy('A'), 'A reconnected once').toHaveLength(2);
	expect(host.createdBy('B'), 'B never reconnected').toEqual([bSession]);
	expect(host.of('B').map((s) => s.id)).toEqual([bSession]);
	expect(host.of('A')[0].shape, 'A rejoined at the shared settings').toEqual(
		A_SHAPE,
	);
});
