/** What is playing, shared by every jukebox on the site: the page, its pop-out and the strip. */
export interface Now {
	id: string;
	title: string;
	genre: string;
	at: number;
	playing: boolean;
	/** Set as the page that played it goes away, so the next page may carry on. */
	left?: boolean;
	when: number;
}

export type Cmd = 'toggle' | 'next' | 'prev';

export type Msg =
	| { type: 'live'; from: string; now: Now; popout: boolean }
	| { type: 'took'; from: string }
	| { type: 'cmd'; to: string; cmd: Cmd };

const KEY = 'kbve:jukebox:now';
/** A player reports every second, so a record older than this has no player behind it. */
export const FRESH_MS = 2500;
/** A track left playing is taken up again on the next page within this. */
export const RESUME_MS = 10 * 60_000;
/** After this the strip no longer offers to resume. */
export const KEEP_MS = 12 * 60 * 60_000;

export function readNow(): Now | null {
	try {
		const n = JSON.parse(localStorage.getItem(KEY) ?? 'null') as Now | null;
		return n && typeof n.id === 'string' && typeof n.when === 'number'
			? n
			: null;
	} catch {
		return null;
	}
}

export function writeNow(n: Now | null) {
	try {
		if (n) localStorage.setItem(KEY, JSON.stringify(n));
		else localStorage.removeItem(KEY);
	} catch {}
}

/** Playing elsewhere at this moment, in another tab or window. */
export const liveElsewhere = (n: Now, t = Date.now()) =>
	n.playing && !n.left && t - n.when < FRESH_MS;

/** Left playing by the page before, recently enough to carry on with. */
export const leftPlaying = (n: Now, t = Date.now()) =>
	n.playing && !!n.left && t - n.when < RESUME_MS;

interface ShareOptions {
	popout?: boolean;
	/** Another player started: this one goes quiet. */
	onTook: () => void;
	onCmd: (cmd: Cmd) => void;
	onLive?: (m: Extract<Msg, { type: 'live' }>) => void;
}

/** One player's part in the sharing: reports what it plays, and keeps to one sound at a time. */
export class Share {
	readonly me = Math.random().toString(36).slice(2);
	private ch: BroadcastChannel | null = null;
	private now: Now | null = null;
	private last = 0;
	private playing = false;
	private heard = false;

	constructor(private o: ShareOptions) {
		try {
			this.ch = new BroadcastChannel('kbve:jukebox');
			this.ch.onmessage = (e) => this.got(e.data as Msg);
		} catch {}
		addEventListener('pagehide', this.leave);
	}

	/** Nothing is said for a player that has not yet sounded: a start the
	 * browser refused leaves the record as the page before left it. */
	report(n: Omit<Now, 'when'>) {
		this.heard ||= n.playing;
		if (!this.heard) return;
		if (n.playing && !this.playing) this.post({ type: 'took', from: this.me });
		const changed = n.playing !== this.playing || n.id !== this.now?.id;
		this.playing = n.playing;
		const t = Date.now();
		this.now = { ...n, when: t };
		if (!changed && t - this.last < 1000) return;
		this.last = t;
		writeNow(this.now);
		this.post({
			type: 'live',
			from: this.me,
			now: this.now,
			popout: !!this.o.popout,
		});
	}

	send(to: string, cmd: Cmd) {
		this.post({ type: 'cmd', to, cmd });
	}

	/** Stops this player's part; `forget` drops the record too. */
	close(forget = false) {
		removeEventListener('pagehide', this.leave);
		this.ch?.close();
		this.ch = null;
		if (forget) writeNow(null);
		else if (this.now)
			writeNow({ ...this.now, playing: false, when: Date.now() });
	}

	private leave = () => {
		if (!this.now) return;
		writeNow({
			...this.now,
			playing: this.o.popout ? false : this.now.playing,
			left: true,
			when: Date.now(),
		});
	};

	private post(m: Msg) {
		try {
			this.ch?.postMessage(m);
		} catch {}
	}

	private got(m: Msg) {
		if (m.type === 'took' && m.from !== this.me) this.o.onTook();
		else if (m.type === 'cmd' && m.to === this.me) this.o.onCmd(m.cmd);
		else if (m.type === 'live' && m.from !== this.me) this.o.onLive?.(m);
	}
}
