import { words } from './words';

/** Where the games' chat is, and the room this one is let into there. */
const SERVER = 'wss://chat.kbve.com/gamechat';
const GAME = 'psx';
/** What the room calls those who play this one: the server says the second until its next release. */
const OURS = ['chuckrpg', GAME];
const ROOM = '#general';
/** How long the server is waited for before it is asked again, at most, in milliseconds. */
const PATIENCE = 15000;
/** How much is kept, how long a line stays once heard, in milliseconds, and how long one can be. */
const KEPT = 40;
const STAYS = 15000;
export const LONGEST = 200;

/** A line for the game itself, which is not said to the room. One with `!` goes, for the room's bots. */
export const command = (text: string): boolean => /^\s*[/\uff0f]/.test(text);

/** One line of it. Without `from` it is the game or the server that tells it; `game` is that of another game's player. */
export interface Line {
	from: string | null;
	text: string;
	at: number;
	game?: string;
}

/** Whether it is there to talk in: not for whoever is not signed in, and not while it is being reached. */
export type State = 'off' | 'opening' | 'on';

/** What the server sends: its own words, and those of everyone in the room. */
interface Frame {
	kind: string;
	sender: string;
	platform?: string;
	channel?: string;
	content: string;
}

/** Talk with everyone else who plays one of the games, through the server that carries it to the rest. */
export class Chat {
	lines: Line[] = [];
	/** What is being written, while it is. */
	typing: string | null = null;
	private socket: WebSocket | null = null;
	private wanted = false;
	private tries = 0;
	private timer = 0;
	/** Until when what is heard is what the server tells of before, in milliseconds. */
	private hush = 0;
	/** Called when someone else says something, as it is said. */
	heard: () => void = () => {};
	/** Called when `state` changes. */
	changed: () => void = () => {};

	constructor(
		/** A token for whoever is signed in, or null for nobody. */
		private readonly token: () => Promise<string | null>,
		private readonly server = SERVER,
		private readonly now = () => performance.now(),
	) {}

	/** Has it be there from now on, for whoever is signed in. */
	start(): void {
		if (this.wanted) return;
		this.wanted = true;
		void this.open();
	}

	stop(): void {
		this.wanted = false;
		clearTimeout(this.timer);
		this.socket?.close();
		this.changed();
	}

	get state(): State {
		return !this.wanted ? 'off' : this.socket?.readyState === WebSocket.OPEN ? 'on' : 'opening';
	}

	private async open(): Promise<void> {
		// Asked anew each time, as a token lasts only so long.
		const token = await this.token().catch(() => null);
		if (!this.wanted) return;
		if (!token) {
			this.wanted = false;
			return this.changed();
		}
		const socket = (this.socket = new WebSocket(`${this.server}?game=${GAME}`, ['kbve.chat', token]));
		socket.onopen = () => {
			// The server tells what was said lately, which has been heard already.
			this.lines = this.lines.filter((l) => l.from === null);
			if (this.tries) this.tell(words('chat.back'));
			this.tries = 0;
			this.hush = this.now() + 1500;
			this.changed();
		};
		socket.onmessage = ({ data }) => this.hear(String(data));
		socket.onclose = () => {
			this.socket = null;
			this.changed();
			if (!this.wanted) return;
			if (!this.tries++) this.tell(words('chat.lost'));
			this.timer = window.setTimeout(() => void this.open(), Math.min(PATIENCE, 1000 * 2 ** this.tries));
		};
	}

	hear(data: string): void {
		let frame: Frame;
		try {
			frame = JSON.parse(data);
		} catch {
			return;
		}
		if (typeof frame?.content !== 'string' || (frame.channel && frame.channel !== ROOM)) return;
		if (frame.kind === 'notice') this.tell(frame.content);
		if (frame.kind !== 'chat') return;
		const game = typeof frame.platform === 'string' && frame.platform && !OURS.includes(frame.platform) ? frame.platform : undefined;
		this.add(String(frame.sender), frame.content, game);
		if (this.now() >= this.hush) this.heard();
	}

	/** Says something to everyone. The server sends it to all but whoever said it. */
	say(text: string): void {
		const said = text.trim().slice(0, LONGEST);
		if (!said) return;
		if (command(said)) return this.tell(words('chat.command'));
		if (!this.wanted) return this.tell(words('chat.signed_out'));
		if (this.socket?.readyState !== WebSocket.OPEN) return this.tell(words('chat.not_yet'));
		this.socket.send(JSON.stringify({ kind: 'chat', sender: '', platform: '', channel: ROOM, content: said }));
		this.add(words('chat.you'), said);
	}

	private tell(text: string): void {
		this.add(null, text);
	}

	private add(from: string | null, text: string, game?: string): void {
		this.lines = [...this.lines, { from, text: text.slice(0, LONGEST), at: this.now(), ...(game && { game }) }].slice(-KEPT);
	}

	/** What is to be seen of it: the last lines while one writes, and else only those that are new. */
	shown(many = 6): { lines: Omit<Line, 'at'>[]; typing: string | null } {
		const fresh = this.typing === null ? this.lines.filter((l) => this.now() - l.at < STAYS) : this.lines;
		return { lines: fresh.slice(-many).map(({ at: _, ...line }) => line), typing: this.typing };
	}

	/** A key while it is being written to. */
	key(e: Pick<KeyboardEvent, 'code' | 'key' | 'ctrlKey' | 'metaKey'>): void {
		const was = this.typing ?? '';
		if (e.code === 'Enter' || e.code === 'NumpadEnter') {
			this.typing = null;
			this.say(was);
		} else if (e.code === 'Escape') this.typing = null;
		else if (e.code === 'Backspace') this.typing = [...was].slice(0, -1).join('');
		else if ([...e.key].length === 1 && !e.ctrlKey && !e.metaKey && [...was].length < LONGEST) this.typing = was + e.key;
	}
}
