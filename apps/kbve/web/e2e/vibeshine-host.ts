import type {
	Browser,
	BrowserContext,
	Page,
	Request,
	Route,
} from '@playwright/test';

const API = '/api/v1/vibeshine';
const PROXY = '/dashboard/vibeshine/proxy';

interface StreamShape {
	width: number;
	height: number;
	fps: number;
	bitrate_kbps: number;
	codec: string;
}

interface HostSession {
	id: string;
	viewer: string;
	shape: StreamShape;
	/** The far end of the stream: a page, in its own process, sending moving video. */
	peer: { context: BrowserContext; page: Page } | null;
}

export interface SessionDelete {
	id: string;
	by: string;
	owner: string | undefined;
}

/** The running app, then the stream shape, must match for a create to share the capture. */
const SHAPE_KEYS = ['width', 'height', 'fps', 'bitrate_kbps', 'codec'] as const;

/**
 * A stand-in for the Vibeshine host that several browser contexts share. Sessions
 * live until deleted, and one that does not match the running stream gets a 400.
 */
export class FakeHost {
	readonly sessions = new Map<string, HostSession>();
	readonly created: { id: string; viewer: string; shape: StreamShape }[] = [];
	readonly deletes: SessionDelete[] = [];
	readonly refused: { viewer: string; error: string }[] = [];
	private app: number | null = null;
	private nextId = 1;

	constructor(
		private readonly browser: Browser,
		private readonly origin: string,
	) {}

	of(viewer: string): HostSession[] {
		return [...this.sessions.values()].filter((s) => s.viewer === viewer);
	}

	createdBy(viewer: string): string[] {
		return this.created.filter((c) => c.viewer === viewer).map((c) => c.id);
	}

	/** Every request of this context is answered here, so none can reach a real host. */
	async serve(context: BrowserContext, viewer: string): Promise<void> {
		await context.route('**/*', (route) => {
			const url = new URL(route.request().url());
			const proxied = /^\/(api\/v1|__dashproxy|dashboard\/[^/]+\/proxy)\//;
			if (url.origin !== this.origin || proxied.test(url.pathname))
				return route.abort();
			return route.continue();
		});
		await context.route(
			(url) =>
				url.origin === this.origin &&
				(url.pathname.startsWith(`${API}/`) ||
					url.pathname.startsWith(`${PROXY}/`)),
			(route) => this.answer(route, viewer),
		);
	}

	/** Kills the far end without a goodbye, as when the network goes. */
	async cut(id: string): Promise<void> {
		const peer = this.sessions.get(id)?.peer;
		if (!peer) throw new Error(`session ${id} has no peer to cut`);
		await peer.page.goto('chrome://crash').catch(() => undefined);
	}

	async close(): Promise<void> {
		await Promise.all([...this.sessions.keys()].map((id) => this.end(id)));
	}

	private async end(id: string): Promise<void> {
		const session = this.sessions.get(id);
		this.sessions.delete(id);
		if (!this.sessions.size) this.app = null;
		await session?.peer?.context.close().catch(() => undefined);
	}

	private async answer(route: Route, viewer: string): Promise<void> {
		const req = route.request();
		const path = new URL(req.url()).pathname;
		if (path === `${API}/status`)
			return route.fulfill({ json: { reachable: true, latency_ms: 1 } });
		if (path === `${PROXY}/api/apps`)
			return route.fulfill({
				json: { apps: [{ name: 'Desktop', id: 1, uuid: 'desktop' }] },
			});
		if (path === `${PROXY}/api/session/status`)
			return route.fulfill({ json: {} });
		if (path === `${API}/webrtc/sessions`)
			return req.method() === 'POST'
				? this.create(route, req, viewer)
				: route.fulfill({
						json: {
							sessions: [...this.sessions.values()].map((s) => ({
								id: s.id,
								video: true,
								audio: true,
								hdr: false,
								...s.shape,
							})),
						},
					});

		const m = /\/webrtc\/sessions\/([^/]+)(?:\/(.+))?$/.exec(path);
		if (!m) return route.fulfill({ status: 404, json: {} });
		const [, id, leg] = m;
		if (!leg && req.method() === 'DELETE') {
			const owner = this.created.find((c) => c.id === id)?.viewer;
			this.deletes.push({ id, by: viewer, owner });
			await this.end(id);
			return route.fulfill({ json: { status: true } });
		}
		const session = this.sessions.get(id);
		if (!session)
			return route.fulfill({
				status: 404,
				json: { error: 'Session not found' },
			});
		if (leg === 'offer') return this.offer(route, req, session);
		// The answer carries every candidate, so the stream has none to add and stays open.
		if (leg === 'ice/stream') return;
		return route.fulfill({ json: { status: true } });
	}

	private create(
		route: Route,
		req: Request,
		viewer: string,
	): Promise<void> {
		const body = req.postDataJSON() as StreamShape & { app_id?: number };
		const running = this.sessions.values().next().value;
		const error = running
			? this.mismatch(running.shape, body)
			: body.app_id === undefined
				? 'No app is running'
				: null;
		if (error) {
			this.refused.push({ viewer, error });
			return route.fulfill({ status: 400, json: { error } });
		}
		this.app ??= body.app_id ?? null;
		const { width, height, fps, bitrate_kbps, codec } = body;
		const shape = { width, height, fps, bitrate_kbps, codec };
		const id = `s${this.nextId++}`;
		this.sessions.set(id, { id, viewer, shape, peer: null });
		this.created.push({ id, viewer, shape });
		return route.fulfill({
			json: { status: true, ice_servers: [], session: { id } },
		});
	}

	private mismatch(
		running: StreamShape,
		asked: StreamShape & { app_id?: number },
	): string | null {
		if (asked.app_id !== undefined && asked.app_id !== this.app)
			return 'Another app is running';
		const key = SHAPE_KEYS.find((k) => running[k] !== asked[k]);
		return key ? `${key} differs from the running stream` : null;
	}

	private async offer(
		route: Route,
		req: Request,
		session: HostSession,
	): Promise<void> {
		const { sdp } = req.postDataJSON() as { sdp: string };
		const context = await this.browser.newContext();
		const page = await context.newPage();
		session.peer = { context, page };
		const answer = await page.evaluate(sendVideo, sdp);
		await route.fulfill({ json: { type: 'answer', sdp: answer } });
	}
}

/** Runs in the host-side page: answers the offer with a canvas that never stops changing. */
async function sendVideo(sdp: string): Promise<string> {
	const canvas = document.createElement('canvas');
	canvas.width = 320;
	canvas.height = 180;
	const draw = canvas.getContext('2d');
	if (!draw) throw new Error('no 2d canvas');
	let frame = 0;
	setInterval(() => {
		draw.fillStyle = `hsl(${(frame++ * 7) % 360} 80% 50%)`;
		draw.fillRect(0, 0, canvas.width, canvas.height);
	}, 50);
	const stream = canvas.captureStream(20);
	const pc = new RTCPeerConnection();
	(window as unknown as { pc: RTCPeerConnection }).pc = pc;
	for (const track of stream.getVideoTracks()) pc.addTrack(track, stream);
	await pc.setRemoteDescription({ type: 'offer', sdp });
	const gathered = new Promise<void>((done) => {
		pc.onicegatheringstatechange = () => {
			if (pc.iceGatheringState === 'complete') done();
		};
	});
	await pc.setLocalDescription(await pc.createAnswer());
	if (pc.iceGatheringState !== 'complete') await gathered;
	return pc.localDescription?.sdp ?? '';
}
