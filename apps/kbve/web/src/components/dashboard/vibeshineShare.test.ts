import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const signedIn = async () => ({ session: { access_token: 't' } });
const supa = vi.hoisted(() => ({
	getSession: async (): Promise<unknown> => ({
		session: { access_token: 't' },
	}),
}));
vi.mock('@/lib/supa', () => ({
	initSupa: vi.fn(),
	getSupa: () => supa,
}));

const { cannotPlay, joinNotice, sessionBody, sharedConfig, viewerCount } =
	await import('./vibeshineShare');
const { DEFAULT_SETTINGS, toStreamConfig } =
	await import('./vibeshineSettings');
const {
	$controlling,
	$hostStatus,
	$lastError,
	$playerState,
	$reconnectAttempt,
	$sessions,
	APP_CLOSED,
	FRESH_TRY_MS,
	NOTHING_RUNNING,
	READ_TIMEOUT_MS,
	DEFAULT_STREAM_CONFIG,
	ICE_REFETCH_MS,
	LEFT_PAGE,
	VibeshineSession,
	YOU_CLOSED,
	closeApp,
	openSession,
	refreshSessions,
} = await import('./vibeshineService');
const { SETTLED_MS, STREAM_FROZEN_MESSAGE } =
	await import('./vibeshineReconnect');

const RUNNING = {
	id: 'theirs',
	video: true,
	width: 1280,
	height: 720,
	fps: 30,
	bitrate_kbps: 5000,
	codec: 'H.264',
	hdr: false,
};

const json = (body: unknown, status = 200) =>
	new Response(JSON.stringify(body), { status });

let calls: { method: string; path: string; body: any }[] = [];
let lists: unknown[][] = [];
let posts: Response[] = [];

beforeEach(() => {
	calls = [];
	vi.stubGlobal('fetch', async (url: string, init?: RequestInit) => {
		const method = init?.method ?? 'GET';
		calls.push({
			method,
			path: url,
			body: init?.body ? JSON.parse(String(init.body)) : undefined,
		});
		if (method === 'POST') return posts.shift()!;
		return json({ sessions: lists.shift() ?? [] });
	});
});
afterEach(() => vi.unstubAllGlobals());

const postBodies = () =>
	calls.filter((c) => c.method === 'POST').map((c) => c.body);
const open = () => openSession(7, DEFAULT_STREAM_CONFIG, () => true);

describe('vibeshine sharing', () => {
	it('reads the running stream, whatever the codec is spelled like', () => {
		expect(sharedConfig([])).toBeNull();
		expect(sharedConfig(null)).toBeNull();
		expect(sharedConfig([{ id: 'x', width: null }])).toBeNull();
		expect(sharedConfig([RUNNING])).toMatchObject({
			width: 1280,
			bitrateKbps: 5000,
			codec: 'h264',
		});
		expect(sharedConfig([{ ...RUNNING, codec: 'H.265' }])?.codec).toBe(
			'hevc',
		);
	});

	it('leaves the app out when there is none', () => {
		expect(sessionBody(DEFAULT_STREAM_CONFIG, null)).not.toHaveProperty(
			'app_id',
		);
	});

	it('says before Play that it will join, and counts only negotiated viewers', () => {
		const ghost = { ...RUNNING, has_remote_offer: false };
		expect(joinNotice(null)).toBeNull();
		expect(joinNotice([])).toBeNull();
		expect(viewerCount([RUNNING, ghost])).toBe(1);
		expect(joinNotice([RUNNING, ghost])).toBe(
			'1 person is connected. You will join watching, at 1280×720, 30 fps, 5 Mbps.',
		);
		expect(joinNotice([RUNNING, RUNNING])).toContain('2 people');
		expect(joinNotice([ghost])).toContain('A stream is already running.');
	});

	it('the first viewer starts their app at their settings', async () => {
		lists = [[]];
		posts = [json({ session: { id: 'mine' } })];
		expect((await open())?.shared).toBe(false);
		expect(postBodies()).toMatchObject([
			{ app_id: 7, width: 1920, bitrate_kbps: 20000 },
		]);
	});

	it('a second viewer joins at the running settings and ends nobody', async () => {
		lists = [[RUNNING]];
		posts = [json({ session: { id: 'mine' } })];
		const opened = await open();
		expect(opened).toMatchObject({
			shared: true,
			created: { session: { id: 'mine' } },
		});
		expect(postBodies()).toMatchObject([
			{ width: 1280, fps: 30, bitrate_kbps: 5000 },
		]);
		expect(postBodies()[0]).not.toHaveProperty('app_id');
		expect(calls.some((c) => c.method === 'DELETE')).toBe(false);
	});

	it('losing the race to start joins the winner', async () => {
		lists = [[], [RUNNING]];
		posts = [
			json({ error: 'different settings' }, 400),
			json({ session: { id: 'mine' } }),
		];
		expect((await open())?.shared).toBe(true);
		expect(postBodies()[1]).toMatchObject({ width: 1280 });
	});

	it('a refusal carries what the host said', async () => {
		lists = [[RUNNING], [RUNNING], [RUNNING]];
		posts = [1, 2, 3].map(() => json({ error: 'host says no' }, 400));
		await expect(open()).rejects.toThrow('host says no');
		expect(postBodies()).toHaveLength(3);
	});

	const noCodec = (name: string) =>
		json(
			{
				error: `${name} is not available on the selected capture adapter.`,
			},
			400,
		);

	it('auto steps down past every codec the host cannot encode', async () => {
		posts = [
			noCodec('HEVC'),
			noCodec('AV1'),
			json({ error: 'still being released' }, 400),
			json({ session: { id: 'mine' } }),
		];
		const config = toStreamConfig(DEFAULT_SETTINGS, ['h264', 'hevc', 'av1']);
		expect(await openSession(7, config, () => true)).toMatchObject({
			created: { session: { id: 'mine' } },
			codec: 'h264',
		});
		expect(postBodies().map((b) => b.codec)).toEqual([
			'hevc',
			'av1',
			'h264',
			'h264',
		]);
		expect(postBodies()[0]).not.toHaveProperty('fallback');
	});

	it('a codec the viewer chose is refused, not swapped', async () => {
		posts = [1, 2, 3].map(() => noCodec('HEVC'));
		const config = toStreamConfig({ ...DEFAULT_SETTINGS, codec: 'hevc' });
		await expect(openSession(7, config, () => true)).rejects.toThrow(
			'HEVC is not available',
		);
		expect(postBodies().every((b) => b.codec === 'hevc')).toBe(true);
	});

	it('a stream this browser cannot decode is refused before joining', async () => {
		const hevc = { ...RUNNING, codec: 'HEVC' };
		expect(cannotPlay(sharedConfig([hevc]), ['h264', 'hevc'])).toBeNull();
		expect(cannotPlay(null, ['h264'])).toBeNull();
		lists = [[hevc]];
		await expect(open()).rejects.toThrow('uses HEVC');
		expect(postBodies()).toEqual([]);
	});

	it('an abandoned stream it cannot decode is left to the host to refuse', async () => {
		lists = [[{ ...RUNNING, codec: 'HEVC', has_remote_offer: false }]];
		posts = [json({ session: { id: 'mine' } })];
		expect((await open())?.shared).toBe(false);
		expect(postBodies()).toMatchObject([{ app_id: 7, codec: 'h264' }]);
	});

	it('an abandoned stream it can decode is matched, since it holds the capture', async () => {
		lists = [[{ ...RUNNING, has_remote_offer: false }]];
		posts = [json({ session: { id: 'mine' } })];
		await open();
		expect(postBodies()).toMatchObject([{ width: 1280 }]);
	});

	it('with no app to name, none is named even when refused', async () => {
		lists = [[RUNNING], [], []];
		posts = [1, 2, 3].map(() => json({ error: 'no' }, 400));
		await expect(
			openSession(null, DEFAULT_STREAM_CONFIG, () => true),
		).rejects.toThrow('no');
		expect(postBodies()).toHaveLength(3);
		for (const body of postBodies())
			expect(body).not.toHaveProperty('app_id');
	});

	it('a cancelled attempt creates nothing', async () => {
		lists = [[]];
		expect(
			await openSession(7, DEFAULT_STREAM_CONFIG, () => false),
		).toBeNull();
		expect(postBodies()).toEqual([]);
	});
});

describe('who is connected', () => {
	it('lists the sessions, and is unknown when the host does not answer', async () => {
		lists = [[RUNNING]];
		await refreshSessions();
		expect($sessions.get()).toHaveLength(1);

		vi.stubGlobal('fetch', async () => new Response('', { status: 502 }));
		await refreshSessions();
		expect($sessions.get()).toBeNull();
		expect($hostStatus.get()?.reachable).toBe(false);
		expect($playerState.get()).not.toBe('auth-required');
	});

	it('a failed session read waits for the next poll', async () => {
		const before = $playerState.get();
		supa.getSession = async () => {
			throw new Error('Not initialized');
		};
		try {
			await expect(refreshSessions()).resolves.toBeUndefined();
			expect($playerState.get()).toBe(before);
		} finally {
			supa.getSession = signedIn;
		}
	});

	it('an unreachable host never escapes the poll', async () => {
		vi.stubGlobal('fetch', async () => {
			throw new TypeError('Load failed');
		});
		await expect(refreshSessions()).resolves.toBeUndefined();
	});

	it('settles when the host status read times out', async () => {
		$hostStatus.set(null);
		vi.stubGlobal('fetch', async () => {
			throw new DOMException('late', 'TimeoutError');
		});
		await expect(refreshSessions()).resolves.toBeUndefined();
		expect($sessions.get()).toBeNull();
		expect($hostStatus.get()).toBeNull();
	});
});

describe('VibeshineSession', () => {
	class FakePeer {
		static last: FakePeer;
		connectionState = 'new';
		closed = false;
		onconnectionstatechange: (() => void) | null = null;
		constructor() {
			FakePeer.last = this;
		}
		addTransceiver() {}
		createDataChannel() {
			return {};
		}
		async createOffer() {
			return { type: 'offer', sdp: 'o' };
		}
		async setLocalDescription() {}
		async setRemoteDescription() {}
		async getStats() {
			if (frames === null) return new Map();
			const v = { id: 'v', type: 'inbound-rtp', kind: 'video' };
			return new Map([['v', { ...v, framesDecoded: frames() }]]);
		}
		close() {
			this.closed = true;
		}
		become(state: string) {
			this.connectionState = state;
			this.onconnectionstatechange?.();
		}
	}
	let frames: (() => number) | null = null;
	let running: unknown[] = [];
	let deleted: string[] = [];
	let created: any[] = [];
	let appRunning: boolean | undefined;
	let refuse: (number | [number, string] | null)[] = [];
	let stall = '';
	let iceFetches = 0;
	let iceEnds = false;
	let offerGone = false;

	beforeEach(() => {
		frames = null;
		running = [];
		deleted = [];
		created = [];
		appRunning = undefined;
		refuse = [];
		stall = '';
		iceFetches = 0;
		iceEnds = false;
		offerGone = false;
		vi.stubGlobal('RTCPeerConnection', FakePeer);
		vi.stubGlobal('document', { hidden: false });
		vi.stubGlobal('fetch', async (url: string, init?: RequestInit) => {
			if (init?.method === 'DELETE') deleted.push(url);
			if (stall && url.endsWith(stall))
				return new Promise((_, no) =>
					init?.signal?.addEventListener('abort', () =>
						no(init.signal?.reason),
					),
				);
			if (url.endsWith('/session/status')) return json({ appRunning });
			if (url.endsWith('/apps/close')) return json({ status: true });
			if (url.endsWith('/status')) return json({ reachable: true });
			if (url.endsWith('/offer') && offerGone) {
				offerGone = false;
				return json({ error: 'gone' }, 410);
			}
			if (url.endsWith('/offer')) return json({ sdp: 'a' });
			if (url.includes('/ice')) iceFetches++;
			if (url.includes('/ice') && iceEnds) return new Response('');
			if (url.includes('/ice'))
				return new Promise((_, no) =>
					init?.signal?.addEventListener('abort', () =>
						no(new Error('aborted')),
					),
				);
			const status = init?.method === 'POST' ? refuse.shift() : null;
			if (status) {
				const [code, error] = [status, 'refused'].flat() as [
					number,
					string,
				];
				return json({ error }, code);
			}
			if (init?.method === 'POST') {
				created.push(JSON.parse(String(init.body)));
				return json({ session: { id: 'mine' } });
			}
			return json({ sessions: running });
		});
	});
	afterEach(() => vi.useRealTimers());

	const play = async () => {
		const session = new VibeshineSession();
		await session.start({} as HTMLVideoElement, 7);
		expect($playerState.get()).toBe('connecting');
		return session;
	};

	it('controls a stream it started and watches one it joined', async () => {
		const first = await play();
		expect($controlling.get()).toBe(true);
		await first.stop();
		running = [RUNNING];
		const second = await play();
		expect($controlling.get()).toBe(false);
		await second.stop();
	});

	it('a reconnect keeps control, whatever session it finds', async () => {
		const session = await play();
		vi.useFakeTimers();
		const before = FakePeer.last;
		before.become('connected');
		running = [RUNNING];
		before.become('failed');
		expect($playerState.get()).toBe('reconnecting');
		await vi.advanceTimersByTimeAsync(1500);
		expect(FakePeer.last).not.toBe(before);
		expect($controlling.get()).toBe(true);
		await session.stop();
	});

	it('leaving the page ends the session before any await', async () => {
		const session = await play();
		session.leave();
		expect(deleted).toEqual(['/api/v1/vibeshine/webrtc/sessions/mine']);
		expect(FakePeer.last.closed).toBe(true);
		expect($playerState.get()).toBe('ended');
		expect($lastError.get()).toBe(LEFT_PAGE);
		await Promise.resolve();
		expect($playerState.get()).toBe('ended');
		await session.stop();
		expect(deleted).toHaveLength(1);
	});

	it('leaving an idle page leaves it idle', () => {
		$playerState.set('idle');
		new VibeshineSession().leave();
		expect($playerState.get()).toBe('idle');
	});

	const NO_APP: [number, string] = [400, 'No running app to resume'];

	const drop = async () => {
		vi.useFakeTimers();
		FakePeer.last.become('connected');
		FakePeer.last.become('failed');
		await vi.advanceTimersByTimeAsync(30_000);
	};

	it('an app closed for everyone ends the stream and is not started again', async () => {
		const session = await play();
		refuse = [NO_APP];
		await drop();
		expect($playerState.get()).toBe('ended');
		expect($lastError.get()).toBe(APP_CLOSED);
		expect(created).toHaveLength(1);
		expect(refuse).toEqual([]);
		await session.stop();
	});

	it('a joiner who never learned what was running does not land on the desktop', async () => {
		running = [RUNNING];
		const session = await play();
		refuse = [NO_APP];
		await drop();
		expect($playerState.get()).toBe('ended');
		expect($lastError.get()).toBe(NOTHING_RUNNING);
		await session.stop();
	});

	it('a stream that was only ever the desktop reconnects to it', async () => {
		running = [RUNNING];
		appRunning = false;
		const session = await play();
		vi.useFakeTimers();
		FakePeer.last.become('connected');
		await vi.advanceTimersByTimeAsync(0);
		FakePeer.last.become('failed');
		await vi.advanceTimersByTimeAsync(1500);
		expect(created).toHaveLength(2);
		expect(created[1]).toMatchObject({ resume: false });
		expect(created[1]).not.toHaveProperty('app_id');
		await session.stop();
	});

	it('a reconnect whose reads stall gives up in time', async () => {
		const timeout = vi.spyOn(AbortSignal, 'timeout');
		timeout.mockImplementation((ms) => {
			const c = new AbortController();
			const late = new DOMException('late', 'TimeoutError');
			setTimeout(() => c.abort(late), ms);
			return c.signal;
		});
		const session = await play();
		stall = '/status';
		vi.useFakeTimers();
		FakePeer.last.become('connected');
		FakePeer.last.become('failed');
		await vi.advanceTimersByTimeAsync(READ_TIMEOUT_MS * 3 + 10_000);
		expect($playerState.get()).toBe('error');
		timeout.mockRestore();
		await session.stop();
	});

	it('a drop with the app still up, or unknown, resumes without naming it', async () => {
		for (const up of [true, undefined]) {
			const session = await play();
			created = [];
			appRunning = up;
			vi.useFakeTimers();
			FakePeer.last.become('connected');
			FakePeer.last.become('failed');
			await vi.advanceTimersByTimeAsync(1500);
			expect(created).toHaveLength(1);
			expect(created[0]).toMatchObject({ resume: true });
			expect(created[0]).not.toHaveProperty('app_id');
			vi.useRealTimers();
			await session.stop();
		}
	});

	/** Connects every new peer as it appears, for as long as given. */
	const connectFor = async (ms: number) => {
		let seen: FakePeer | null = null;
		for (let t = 0; t < ms; t += 500) {
			if (FakePeer.last !== seen && $playerState.get() !== 'signaling') {
				seen = FakePeer.last;
				seen.become('connected');
			}
			await vi.advanceTimersByTimeAsync(500);
		}
	};

	it('a stream that connects but always freezes gives up', async () => {
		const session = await play();
		created = [];
		frames = () => 5;
		vi.useFakeTimers();
		await connectFor(120_000);
		expect(created).toHaveLength(3);
		expect($playerState.get()).toBe('error');
		expect($lastError.get()).toBe(STREAM_FROZEN_MESSAGE);
		await session.stop();
	});

	it('a picture that held earns its retries back', async () => {
		const session = await play();
		let n = 0;
		frames = () => ++n;
		vi.useFakeTimers();
		for (let drop = 0; drop < 5; drop++) {
			await connectFor(SETTLED_MS + 3000);
			expect($playerState.get()).toBe('streaming');
			FakePeer.last.become('failed');
			expect($reconnectAttempt.get()).toBe(1);
			await vi.advanceTimersByTimeAsync(1500);
		}
		await session.stop();
	});

	it('a codec that never shows a frame is swapped for the next', async () => {
		vi.stubGlobal('RTCRtpReceiver', {
			getCapabilities: () => ({
				codecs: ['video/H264', 'video/H265', 'video/AV1'].map(
					(mimeType) => ({ mimeType }),
				),
			}),
		});
		const session = new VibeshineSession();
		await session.start({} as HTMLVideoElement, 7, {
			...DEFAULT_STREAM_CONFIG,
			codec: 'hevc',
		});
		frames = () => 0;
		vi.useFakeTimers();
		await connectFor(120_000);
		expect(created.map((c) => c.codec)).toEqual([
			'hevc',
			'av1',
			'h264',
			'h264',
		]);
		await session.stop();
	});

	it('closing the app from this page ends its own stream', async () => {
		await play();
		await closeApp();
		expect($playerState.get()).toBe('ended');
		expect($lastError.get()).toBe(YOU_CLOSED);
		expect(FakePeer.last.closed).toBe(true);
	});

	it.each([410, 504])('a %i is tried afresh once, then explained', async (n) => {
		vi.useFakeTimers();
		refuse = [n];
		const session = new VibeshineSession();
		const first = session.start({} as HTMLVideoElement, 7);
		await vi.advanceTimersByTimeAsync(FRESH_TRY_MS - 10);
		expect(created).toEqual([]);
		await vi.advanceTimersByTimeAsync(20);
		await first;
		expect(created).toHaveLength(1);
		await session.stop();

		refuse = [n, n];
		created = [];
		const again = new VibeshineSession();
		const second = again.start({} as HTMLVideoElement, 7);
		await vi.advanceTimersByTimeAsync(FRESH_TRY_MS + 10);
		await second;
		expect($playerState.get()).toBe('error');
		expect($lastError.get()).toContain('too long');
		expect(refuse).toEqual([]);
		expect(created).toEqual([]);
		await again.stop();
	});

	it('a fresh try after its session was made resumes, never relaunching the app', async () => {
		vi.useFakeTimers();
		offerGone = true;
		const session = new VibeshineSession();
		const started = session.start({} as HTMLVideoElement, 7);
		await vi.advanceTimersByTimeAsync(FRESH_TRY_MS + 10);
		await started;
		expect(created).toHaveLength(2);
		expect(created[0]).toMatchObject({ app_id: 7 });
		expect(created[1]).toMatchObject({ resume: true });
		expect(created[1]).not.toHaveProperty('app_id');
		await session.stop();
	});

	it('leaving during the wait for a fresh try calls it off', async () => {
		vi.useFakeTimers();
		refuse = [504];
		const session = new VibeshineSession();
		const started = session.start({} as HTMLVideoElement, 7);
		await vi.advanceTimersByTimeAsync(10);
		await session.stop();
		await vi.advanceTimersByTimeAsync(FRESH_TRY_MS * 2);
		await started;
		expect(created).toEqual([]);
		expect($playerState.get()).toBe('idle');
	});

	it('a 403 is not tried again', async () => {
		refuse = [403];
		const session = new VibeshineSession();
		await session.start({} as HTMLVideoElement, 7);
		expect($playerState.get()).toBe('error');
		expect(created).toEqual([]);
		await session.stop();
	});

	it('an ICE stream that keeps ending is asked for at once, then at a steady pace', async () => {
		iceEnds = true;
		vi.useFakeTimers();
		const session = await play();
		await vi.advanceTimersByTimeAsync(10);
		expect(iceFetches).toBe(1);
		await vi.advanceTimersByTimeAsync(ICE_REFETCH_MS * 3);
		expect(iceFetches).toBe(4);
		await session.stop();
		await vi.advanceTimersByTimeAsync(ICE_REFETCH_MS * 3);
		expect(iceFetches).toBe(4);
	});
});
