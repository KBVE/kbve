import { ZoneRefusalKind } from '../rows';
import { KNOWS, type Zone } from './zone';

/** Why the zone turned one away. */
export type Refusal = 'sign_in' | 'full' | 'old' | 'elsewhere';
/** Whose character the next line is for, or null where the zone is to keep nothing. */
export type Plays = { slot: number; page: number } | null;
const WHY: Record<number, Refusal> = { [ZoneRefusalKind.sign_in]: 'sign_in', [ZoneRefusalKind.full]: 'full', [ZoneRefusalKind.ground]: 'old', [ZoneRefusalKind.elsewhere]: 'elsewhere' };
/** How long it waits before it tries again: after one failure, at most, and when the zone was full, in milliseconds. */
const [SOON, LATE, FULL] = [1000, 30_000, 20_000];
/** The same for an account's character, whose player waits for it: sooner, and never much later. */
const [HASTE, LEAST] = [250, 3000];
/** How long the zone may be silent, and how long it may take to give a seat, before the line is taken for dead, in seconds. */
const [SILENT, SEATS] = [3, 10];
/** How often one who is signed in is turned away before that is believed: the zone may not have the keys yet. */
const DOUBTS = 4;

export interface Look {
	worn: string[];
	held: string;
	/** Those who go with them, a line each as `ZoneClient.look` has them. */
	allies: string[];
}

type Socket = Pick<WebSocket, 'send' | 'close' | 'readyState' | 'binaryType'> & { onopen: unknown; onmessage: unknown; onclose: unknown };

/** The line to the zone. It is opened again when it is lost, until it is no longer wanted. */
export class Link {
	/** What it tells of: that it is there, was lost, or why it was turned away; and that who plays an account's character is signed `out`. */
	onnews: (news: 'on' | 'lost' | 'out' | Refusal) => void = () => {};
	/** Called as the zone lets the player in, before anything else it tells. */
	onwelcome: () => void = () => {};
	/** Called when it has told of the player's own character. */
	onown: () => void = () => {};
	/** Called when it has told of the trade the player is in. */
	ontable: () => void = () => {};
	/** Called with the tick of each snapshot. */
	onheard: (tick: number) => void = () => {};
	/** Called whenever there is no line any more, and nothing it told of holds. */
	ongone: () => void = () => {};
	/** Called when it has told of the houses. */
	onthings: () => void = () => {};
	private socket: Socket | null = null;
	private signed = false;
	private wanted: (() => { x: number; y: number; z: number; below: boolean; look: Look }) | null = null;
	private timer: ReturnType<typeof setTimeout> | undefined;
	private tries = 0;
	/** How often the zone would not have them signed in since it last let them in. */
	private refused = 0;
	private seated = false;
	/** For how long nothing was heard on a line that is there, in seconds. */
	private silent = 0;
	private plays: Plays = null;

	constructor(
		private readonly server: string,
		private readonly zone: Zone,
		private readonly who: () => Promise<{ name: string; token: string }>,
		private readonly dial: (url: string) => Socket = (url) => new WebSocket(url),
	) {}

	/** The player's number, once they have a place. */
	me = 0;

	get on(): boolean {
		return this.seated;
	}

	/** Asks for a place in the valley, where and as `from` has the player once there is a line. */
	enter(from: NonNullable<Link['wanted']>, plays: Plays = null): void {
		this.wanted = from;
		this.plays = plays;
		this.tries = this.refused = 0;
		void this.open();
	}

	leave(): void {
		this.wanted = null;
		clearTimeout(this.timer);
		this.hang();
	}

	private hang(): void {
		const { socket } = this;
		this.socket = null;
		if (socket) {
			socket.onopen = socket.onmessage = socket.onclose = null;
			socket.close();
		}
		this.seated = false;
		this.zone.part();
		this.ongone();
	}

	/** Tries again, later each time; the first time it is told of. */
	private again(quiet = false): void {
		if (!quiet && this.tries === 0) this.onnews('lost');
		const [soon, late] = this.plays && !quiet ? [HASTE, LEAST] : [SOON, LATE];
		// All who are turned out by a release do not come back in the same moment.
		this.later(Math.min(late, soon * 2 ** this.tries++) * (this.plays && !quiet ? 0.75 + Math.random() / 4 : 1));
	}

	/** Time goes by for whoever waits or plays: a line that nothing comes by is let go of. */
	waits(dt: number): void {
		if (!this.socket || !this.plays) return;
		this.silent += dt;
		if (this.silent > (this.seated ? SILENT : SEATS)) this.lost();
	}

	/** Tries at once, as there may be a network again. */
	wakes(): void {
		if (!this.wanted || this.seated) return;
		clearTimeout(this.timer);
		this.tries = 0;
		if (this.socket) this.hang();
		void this.open();
	}

	private later(wait: number): void {
		clearTimeout(this.timer);
		this.timer = setTimeout(() => void this.open(), wait);
	}

	private async open(): Promise<void> {
		const asked = this.wanted;
		// Asked anew each time, as a token lasts only so long.
		const who = await this.who().catch(() => null);
		if (!asked || this.wanted !== asked || this.socket) return;
		if (!who) return this.again();
		const { name, token } = who;
		this.signed = token !== '';
		const socket = (this.socket = this.dial(this.server));
		this.silent = 0;
		socket.binaryType = 'arraybuffer';
		socket.onopen = () => {
			const { x, y, z, below, look } = asked();
			this.zone.plays(this.plays?.slot ?? -1, this.plays?.page ?? 0);
			socket.send(this.zone.join(name, token, x, y, z, below, look.worn, look.held, look.allies) as Uint8Array<ArrayBuffer>);
		};
		socket.onmessage = ({ data }: MessageEvent<ArrayBuffer>) => this.hear(new Uint8Array(data));
		socket.onclose = () => this.lost();
	}

	private lost(): void {
		this.hang();
		if (!this.wanted) return;
		this.again();
	}

	private hear(frame: Uint8Array): void {
		this.silent = 0;
		const [what, much, tick] = this.zone.hear(frame);
		if (what === 2) {
			if (!this.seated) {
				this.seated = true;
				this.tries = this.refused = 0;
				this.onnews('on');
			}
			this.onheard(tick);
		}
		// Deeds of a kind it does not know would be refused, and what they brought lost.
		if (what === 1 && this.plays && this.zone.knows() < KNOWS) return this.lost();
		if (what === 1) {
			this.me = much;
			this.onwelcome();
		}
		if (what === 5) this.onown();
		if (what === 6) this.ontable();
		if (what === 1 || what === 4) this.onthings();
		if (what !== 3) return;
		const why = WHY[much] ?? 'full';
		this.hang();
		if (why === 'sign_in' && (this.signed || this.plays)) {
			const doubts = this.refused++;
			if (doubts < DOUBTS) return this.again(true);
			// With a token it may be the zone that is at fault, and an account's character has nowhere else to be.
			if (this.plays && this.signed) {
				if (doubts === DOUBTS) this.onnews(why);
				return this.again(true);
			}
		}
		this.onnews(why === 'sign_in' && this.plays ? 'out' : why);
		if (why === 'full') this.later(FULL);
		else this.wanted = null;
	}

	send(frame: Uint8Array): void {
		if (frame.length && this.socket?.readyState === 1) this.socket.send(frame as Uint8Array<ArrayBuffer>);
	}
}
