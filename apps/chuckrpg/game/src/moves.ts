import { Euler, Quaternion, Vector3 } from 'three';
import { GRIPPING, STRIKING, type Arm, type Grasp, type Pose, type Triple, type Wrist } from './arms';
import strikes from './strikes.json';
import { hop } from './swing';
import { SLANT } from './sword';

export type MoveName = 'swing' | 'cast' | 'flick';

const SWORD: Pose = { at: [0.19, -0.15, -0.44], point: [-0.23, 0.27, -0.93], palm: [-0.97, -0.18, 0.19], curl: 1 };
/** A staff at rest, its crystal up and ahead on the right; one let hang, as it is walked with; and one held across to meet a blow. */
const STAVE = wielding([0.24, -0.31, -0.45], [-0.16, 0.84, -0.52], [-0.3, -0.1, -0.95]);
const WALKING = wielding([0.31, -0.5, -0.36], [-0.06, 0.95, -0.3], [-0.3, -0.1, -0.95]);
const CROSSED = wielding([0.2, -0.2, -0.46], [-0.9, 0.42, -0.12], [-0.1, 0.1, -1]);
const FREE: Pose = { at: [0.18, -0.16, -0.37], point: [-0.35, 0.3, -0.88], palm: [-0.8, -0.6, 0.1], curl: 0.5 };
/** Drawn in and down, clear of the sword's way. */
const AWAY: Pose = { at: [0.25, -0.25, -0.28], point: [-0.3, 0.35, -0.85], palm: [-0.8, -0.6, 0.1], curl: 0.75 };
const BLOCK: Pose = { at: [0.22, -0.1, -0.4], point: [-0.1, 0.64, -0.77], palm: [-0.43, -0.72, -0.54], curl: 1 };
const BRACE: Pose = { at: [0.16, -0.16, -0.4], point: [0, 0.8, -0.5], palm: [-0.1, -0.5, -0.8], curl: 0.2 };

/** Hanging as the idle clip of `character.glb` has them, measured from the eyes: others see that body. The right wrist is as near to it as a grip lets it be. */
const HANGS: Record<'l' | 'r', Pose> = {
	l: { at: [0.31, -0.77, -0.08], point: [0.26, -0.87, -0.42], palm: [-0.68, -0.47, 0.55], curl: 0.15 },
	r: { at: [0.22, -0.77, 0.22], point: [0.2, -0.97, 0.13], palm: [-0.92, -0.38, 0.14], curl: 0.15 },
};
/** How long hands are out with nothing to do before they hang, in seconds, and how quickly they go down and come up. */
export const RELAXES = 4;
const LOWERS = 3;
const LIFTS = 14;

/** Down to something on the floor. */
const FETCH: Pose = { at: [0.05, -0.13, -0.58], point: [-0.25, -0.2, -0.95], palm: [-0.35, -0.9, 0.1], curl: 0.35 };

interface Key {
	t: number;
	pose: Pose;
}

interface Move {
	hand: 'l' | 'r';
	length: number;
	keys: Key[];
	/** When the next press may take over. */
	open: number;
	/** When its edge is live from. */
	wind?: number;
}

/** The time a strike takes to come back to rest, and to reach its wind-up from there. */
const RETURN = 0.34;
const WIND = 0.13;

/** The fist at `at` whose sword points along `blade`, its knuckles as near `point` as that allows. */
export function wielding(at: Triple, blade: Triple, point: Triple): Pose {
	const b = new Vector3(...blade).normalize();
	const k = new Vector3(...point);
	k.addScaledVector(b, -k.dot(b)).normalize();
	const ahead = k.clone().multiplyScalar(Math.cos(SLANT)).addScaledVector(b, Math.sin(SLANT));
	const across = b.multiplyScalar(Math.cos(SLANT)).addScaledVector(k, -Math.sin(SLANT));
	return { at, point: ahead.toArray(), palm: across.cross(ahead).toArray(), curl: 1 };
}

/** The cuts bake/strikes.mjs fits to the arm: across, back, and down. */
export const STRIKES: Move[] = strikes.map(({ keys }) => {
	const last = keys[keys.length - 1][0] + WIND;
	return {
		hand: 'r',
		wind: WIND,
		open: last,
		length: last + RETURN,
		keys: keys.map(([t, ...v]) => ({ t: t + WIND, pose: wielding(v.slice(0, 3) as Triple, v.slice(3, 6) as Triple, v.slice(6, 9) as Triple) })),
	};
});

/** How much slower a staff is than a sword. */
const HEAVY = 1.5;
/** The same with a staff. */
export const BLOWS: Move[] = STRIKES.map(({ keys, length, open, ...move }) => ({ ...move, wind: WIND * HEAVY, open: open * HEAVY, length: length * HEAVY, keys: keys.map(({ t, pose }) => ({ t: t * HEAVY, pose })) }));

/** The strike that is jumped into. */
const JUMPED = 2;

/** The strikes that come from either side of the view; the rest do for what is in its middle. */
const FROM = { right: 0, left: 1 };

/** The left hand's push. Like a strike, it leaves from the resting pose and returns to it. */
const CAST: Move = {
	hand: 'l',
	length: 0.7,
	open: 0.7,
	keys: [
		{ t: 0.16, pose: { at: [0.15, -0.16, -0.28], point: [-0.2, 0.9, -0.4], palm: [-0.2, -0.4, -0.9], curl: 0.55 } },
		{ t: 0.28, pose: { at: [0.1, -0.1, -0.46], point: [-0.1, 0.9, -0.3], palm: [0, -0.3, -0.95], curl: 0.05 } },
		{ t: 0.45, pose: { at: [0.1, -0.1, -0.45], point: [-0.1, 0.9, -0.3], palm: [0, -0.3, -0.95], curl: 0.05 } },
	],
};

/** A staff raised, its crystal before the eyes, and thrust at what is looked at. */
const THRUST: Move = {
	hand: 'r',
	length: 1,
	open: 1,
	keys: [
		{ t: 0.3, pose: wielding([0.2, -0.26, -0.4], [-0.2, 0.62, -0.76], [-0.3, -0.5, -0.8]) },
		{ t: 0.4, pose: wielding([0.2, -0.25, -0.4], [-0.2, 0.62, -0.76], [-0.3, -0.5, -0.8]) },
		{ t: 0.5, pose: wielding([0.15, -0.21, -0.6], [-0.16, 0.24, -0.96], [-0.25, -0.95, -0.2]) },
		{ t: 0.66, pose: wielding([0.15, -0.21, -0.58], [-0.16, 0.27, -0.95], [-0.25, -0.95, -0.2]) },
	],
};
/** A wand flicked at it. */
const FLICK: Move = {
	hand: 'r',
	length: 0.45,
	open: 0.45,
	keys: [
		{ t: 0.07, pose: wielding([0.2, -0.13, -0.42], [-0.1, 0.85, -0.5], [-0.3, -0.5, -0.8]) },
		{ t: 0.14, pose: wielding([0.15, -0.15, -0.54], [-0.16, 0.16, -0.97], [-0.25, -0.95, -0.2]) },
		{ t: 0.24, pose: wielding([0.15, -0.15, -0.53], [-0.16, 0.2, -0.97], [-0.25, -0.95, -0.2]) },
	],
};

/** Where a cast stays while it is held: the arm out, before it draws back. */
const HELD = 0.4;

/** How far a sword at rest drifts about its hand, in radians. */
const DRIFT = 0.035;

const ease = (t: number) => t * t * (3 - 2 * t);

export interface Aim {
	at: Vector3;
	turn: Quaternion;
	curl: number;
	/** What the hand closes on, and how far it is shaped to that rather than to a fist. */
	round?: Grasp;
	fit?: number;
}

export const blend = (a: Aim, b: Aim, t: number): Aim => ({ at: a.at.clone().lerp(b.at, t), turn: a.turn.clone().slerp(b.turn, t), curl: a.curl + (b.curl - a.curl) * t, round: a.round ?? b.round, fit: (a.fit ?? 0) + ((b.fit ?? 0) - (a.fit ?? 0)) * t });

/** Where the sword goes at the left hip, and how long the hand takes there, and to bring it up again, in seconds. */
export const HIP = wielding([0.04, -0.42, -0.25], [-0.25, -0.71, 0.52], [-0.01, 0.44, -0.85]);
/** The same over the right shoulder, for a staff. */
export const SHOULDER = wielding([0.24, -0.06, -0.12], [-0.3, 0.93, 0.2], [0, 0.2, -0.98]);
export const SHEATHES = 0.3;
export const DRAWS = 0.28;

/** Both hands, a frame at a time. */
export class Hands {
	move: { name: MoveName; t: number; plan: Move } | null = null;
	/** The last strike there was. */
	private combo = STRIKES.length - 1;
	/** Says which side the next strike should come from, or null if it does not matter. */
	side: () => 'left' | 'right' | null = () => null;
	private pressed = false;
	/** What the left hand is reaching for, whatever else it was about, and how far it has got, 0 to 1. */
	touch: { aim: () => Aim; out: number } | null = null;
	/** What the right hand is at instead of holding a sword, and how far it is there, 0 to 1. */
	works: { aim: () => Aim; out: number } | null = null;
	/** Whether there is a shield to meet blows with, so that the sword need not. */
	shielded = false;
	/** How the left hand carries something while it has nothing else to do, and how far it has got with that, 0 to 1. */
	holds: { pose: Pose; out: number } | null = null;
	/** The same for the right, when there is no sword in it. */
	bears: { pose: Pose; out: number } | null = null;
	/** Whether there is a sword in the right hand, how far that is down to one on the floor, and how hot the hilt in it is, 0 to 1 each. */
	armed = true;
	/** Whether what the right hand has is a staff or a wand, whether that is out or not. */
	pole: 'staff' | 'wand' | null = null;
	fetches = 0;
	shivers = 0;
	/** Whether a hand is on its way to something on the floor or in a wall, or back: nothing is begun until it is. */
	gathers = false;
	/** How far both are drawn in for a roll, 0 to 1. Nothing is begun until they are out again. */
	tucked = 0;
	/** How far the right hand is open. */
	private empty = 0;
	/** Casts as soon as the hands are free, and keeps the hand out until it is let go. */
	holding = false;
	/** Where the sword hand was when a strike took over, so a combo flows on rather than starting from rest. */
	private from: Aim | null = null;
	private last: Aim | null = null;
	private guard = 0;
	private stride = 0;
	private pace = 0;
	private breath = 0;
	/** How long the hands have had nothing to do, in seconds, and how far they hang, 0 to 1. */
	private unused = 0;
	private hangs = 0;
	private had = true;
	/** How far the sword's wrist is let past a resting grip, 0 to 1. */
	private loose = 0;
	/** How far the hands trail a jump or a landing, in metres. */
	private trail = 0;

	constructor(
		readonly left: Arm,
		readonly right: Arm,
	) {}

	/** Whether there is a staff in the right hand, which spells gather at. */
	get staffed(): boolean {
		return this.pole === 'staff' && this.armed;
	}

	/** Whether the left hand has a spell in it. */
	get conjures(): boolean {
		return !this.staffed && (this.holding || this.move?.name === 'cast');
	}

	/** Where what the right hand has is put away. */
	get hip(): Pose {
		return this.pole === 'staff' ? SHOULDER : HIP;
	}

	/** Begins a move. A swing pressed during a swing is kept, and follows when that one opens. */
	start(name: MoveName): void {
		if (this.works || this.gathers || this.tucked || (name !== 'cast' && !this.armed)) return;
		if (!this.move) this.begin(name, name === 'swing' ? this.next() : this.combo);
		else if (name === 'swing' && this.move.name === 'swing') this.pressed = true;
	}

	/** What is to one side is struck from there, to be met first; else each strike follows on from the last. */
	private next(): number {
		const from = this.side();
		return from ? FROM[from] : (this.combo + 1) % STRIKES.length;
	}

	/** Puts a move at a moment, for a still picture. */
	show(name: MoveName, t: number, strike = 0): void {
		this.begin(name, strike);
		this.move!.t = t;
	}

	private begin(name: MoveName, strike: number): void {
		this.combo = strike;
		this.pressed = false;
		const plan = name === 'swing' ? (this.staffed ? BLOWS : STRIKES)[strike] : name === 'flick' ? FLICK : this.staffed ? THRUST : CAST;
		this.from = plan === CAST ? null : this.last;
		this.move = { name, t: 0, plan };
	}

	/** The strike whose edge is live, or null: not the wind-up, nor the way back. */
	get cutting(): object | null {
		const m = this.move;
		return m?.name === 'swing' && m.t >= m.plan.wind! && m.t <= m.plan.open + 0.04 ? m : null;
	}

	/** How far off the floor the last strike of the three takes them, in metres: they come down as it does. */
	get hop(): number {
		const m = this.move;
		return m?.name === 'swing' && (m.plan === STRIKES[JUMPED] || m.plan === BLOWS[JUMPED]) ? hop(m.t / m.plan.open) : 0;
	}

	/** How bright the left hand's spell is, 0 to 1. */
	get charge(): number {
		if (this.move?.name !== 'cast') return 0;
		const { t, plan } = this.move;
		return Math.min(1, t / 0.2) * Math.min(1, Math.max(0, plan.length - 0.1 - t) / 0.2);
	}

	/** `speed` is the walk, 0 to 1; `rise` how fast the body goes up, in metres a second. */
	update(dt: number, speed: number, blocking: boolean, rise = 0): void {
		const near = 1 - Math.exp(-dt * 14);
		this.guard += ((blocking && !this.move ? 1 : 0) - this.guard) * near;
		this.pace += (speed - this.pace) * near;
		this.stride += dt * 9 * this.pace;
		this.breath += dt;
		this.trail += (Math.min(0.05, Math.max(-0.05, rise * -0.012)) - this.trail) * near;
		if (this.holding && !this.move && !this.works && !this.gathers && !this.tucked) this.begin('cast', this.combo);
		if (this.move) {
			const t = this.move.t + dt;
			this.move.t = this.holding && this.move.name === 'cast' && this.move.t <= HELD ? Math.min(HELD, t) : t;
			if (this.pressed && this.move.t >= this.move.plan.open) this.begin('swing', this.next());
			else if (this.move.t >= this.move.plan.length) this.move = null;
		}
		const used = blocking || this.move || this.touch || this.works || this.holding || this.gathers || this.tucked || this.fetches || this.armed !== this.had;
		this.had = this.armed;
		this.unused = used ? 0 : this.unused + dt;
		const hang = this.unused > RELAXES;
		this.hangs += ((hang ? 1 : 0) - this.hangs) * (1 - Math.exp(-dt * (hang ? LOWERS : LIFTS)));
		this.loose += ((this.move && this.move.plan !== CAST && this.move.t < this.move.plan.open ? 1 : 0) - this.loose) * near;
		this.empty += ((this.armed ? 0 : 1) - this.empty) * near;
		const wrist = (k: keyof Wrist) => GRIPPING[k] + (STRIKING[k] - GRIPPING[k]) * this.loose;
		this.right.limits = { flex: wrist('flex'), extend: wrist('extend'), radial: wrist('radial'), ulnar: wrist('ulnar') };
		const [rest, guard] = this.pole === 'staff' ? [STAVE, CROSSED] : [SWORD, this.pole ? SWORD : BLOCK];
		this.hand(this.right, 'r', rest, this.shielded ? rest : guard);
		this.hand(this.left, 'l', FREE, BRACE);
	}

	private hand(arm: Arm, side: 'l' | 'r', rest: Pose, guard: Pose): void {
		// A hand with a sword in it stays shut.
		const eased = (pose: Pose) => blend(arm.aim(pose), arm.aim(pose === STAVE ? WALKING : pose === SWORD ? { ...HANGS[side], curl: 1 } : HANGS[side]), ease(this.hangs));
		let aim = blend(eased(rest), arm.aim(guard), ease(this.guard));
		const m = this.move;
		if (m && m.plan.hand === side) {
			const { keys, length } = m.plan;
			const stops = [{ t: 0, aim: this.from ?? aim }, ...keys.map((k) => ({ t: k.t, aim: arm.aim(k.pose) })), { t: length, aim }];
			const i = Math.max(1, stops.findIndex((s) => s.t > m.t));
			const [a, b] = [stops[i - 1], stops[i]];
			const t = (m.t - a.t) / (b.t - a.t);
			// A strike's keys are every frame of it and carry their own timing; only its way back is eased.
			aim = blend(a.aim, b.aim, m.name === 'swing' && i < stops.length - 1 ? t : ease(t));
		}
		if (m && m.name === 'swing' && side === 'l') aim = blend(aim, arm.aim(AWAY), Math.sin(Math.PI * Math.min(1, m.t / m.plan.length)) ** 0.7);
		if (side === 'r' && this.empty > 1e-3) aim = blend(aim, eased(FREE), this.empty);
		if (side === 'r' && this.bears) aim = blend(aim, arm.aim(this.bears.pose), ease(this.bears.out));
		if (side === 'r' && this.fetches) aim = blend(aim, arm.aim(FETCH), ease(this.fetches));
		if (side === 'l' && this.holds) aim = blend(aim, arm.aim(this.holds.pose), ease(this.holds.out));
		const busy = side === 'l' ? this.touch : this.works;
		const still = busy ? 1 - ease(busy.out) : 1;
		if (still < 1) aim = blend(busy!.aim(), aim, still);
		if (this.tucked) aim = blend(aim, arm.aim({ ...AWAY, curl: aim.curl }), this.tucked);
		if (side === 'r') this.last = aim;
		aim = { ...aim, at: aim.at.clone() };
		const phase = side === 'l' ? Math.PI : 0;
		aim.at.x += Math.sin(this.stride + phase) * 0.012 * this.pace * still;
		aim.at.y += (-Math.abs(Math.cos(this.stride + phase)) * 0.016 * this.pace + Math.sin(this.breath * 1.6 + phase) * 0.003 + this.trail) * still;
		if (side === 'r') {
			const much = DRIFT * (1 - this.loose) * (1 - ease(this.guard)) * still;
			aim.turn = new Quaternion().setFromEuler(new Euler(Math.sin(this.breath * 0.9) * much, 0, Math.sin(this.breath * 0.63 + 1) * much)).multiply(aim.turn);
		}
		if (side === 'r' && this.shivers > 0.2) {
			const much = (this.shivers - 0.2) * 0.006;
			aim.at.x += Math.sin(this.breath * 71) * much;
			aim.at.y += Math.sin(this.breath * 57 + 1) * much;
		}
		const loose = side === 'l' ? Math.sin(this.breath * 1.1) * 0.03 : 0;
		arm.apply(aim.at, aim.turn, Math.min(1, aim.curl + loose), aim.round, aim.fit);
	}
}
