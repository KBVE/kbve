import { BufferAttribute, BufferGeometry, DoubleSide, Mesh, ShaderMaterial, Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import type { Spot } from '../dungeon';
import type { Foe } from '../foe';
import { Body, Enemy, Folk, type Game } from '../game';
import { HOLY, Motes, over } from '../sorcery';
import { exposed } from '../systems/folk';
import { CAMP, allied, called, company, home, join, remove } from '../systems/foes';
import { beside } from '../walker';
import { words } from '../words';

/** How long it rests, which its row says nothing of, and how long when nobody was there to answer, in seconds. */
export const RESTS = 60;
const UNHEARD = 6;
/** How far off it is heard, in metres. */
const HEARS = 14;
/** How much of what they are hurt those who hear it get over, how much harder they strike, as shares, and for how long, in seconds. */
const STEADIES = 0.2;
const HEARTENS = 0.4;
const LONG = 15;
/** What it does for another player who hears it, in points of health. */
const LIFTS = 5;
/** How long after the call the first of the camp comes and how long between them, how long they stay, and how long they have to get out of sight, in seconds. */
const ANSWERS = 0.5;
const APART = 0.9;
const STAYS = 45;
const PARTS = 14;
/** How long until a way out is looked for again, in seconds. */
const AGAIN = 1;
/** How far off by the way there they come from, and how near is in view whatever is between, in metres. */
const EDGE = 11;
const NEAR = 4;
/** Each way they may come from, round from straight behind the player, in radians. */
const ROUND = [0, 0.7, -0.7, 1.4, -1.4, 2.1, -2.1, Math.PI];
/** How long the sound takes to run out, in seconds, how many waves of it there are, and how far apart. */
const RUNS = 2;
const WAVES = 3;
const LAGS = 0.13;
const SPOKES = 40;
const BANDS = 9;
/** How high a wave stands, on stone and over grass, and how long it trails, in metres. */
const STANDS = [0.34, 1.05];
const TRAILS = 0.75;

/** Where those come from who are not to be seen coming: the first place out of sight, with none looked for after it, or else the furthest off. */
export function unseen(all: Iterable<Spot | null>, from: Spot, sees: (at: Spot) => boolean): Spot | null {
	let [best, most]: [Spot | null, number] = [null, 0];
	for (const at of all) {
		if (!at) continue;
		const far = Math.hypot(at.x - from.x, at.z - from.z);
		if (far > NEAR && !sees(at)) return at;
		if (far > most) [best, most] = [at, far];
	}
	return best;
}

/** How far a wave has run after `t` of its time, 0 to 1. */
export const runs = (t: number): number => (t <= 0 ? 0 : t >= 1 ? 1 : 1 - (1 - t) ** 1.8);

/** Whether the player sees someone who stands at `at`. */
function sees(game: Game, { x, z }: Spot): boolean {
	const { camera } = game.stage;
	const at = new Vector3(x, game.feet.y + 1.2, z);
	const to = at.clone().sub(camera.position).setY(0).normalize();
	return to.dot(camera.getWorldDirection(new Vector3()).setY(0).normalize()) > 0.6 && !game.ground.struck(camera.position, at, true);
}

/** Waves of golden sound that run out over the ground, each a low curtain with a trail behind it. */
class Waves {
	readonly mesh: Mesh<BufferGeometry, ShaderMaterial>;
	readonly uniforms = { uDone: { value: 0 } };
	/** How high the ground is at each step out along each spoke, and how far each goes before a wall, in metres. */
	private readonly highs = new Float32Array(SPOKES * (BANDS + 1));
	private readonly ends = new Float32Array(SPOKES);
	private readonly foot = new Vector3();
	private stands = STANDS[0];

	constructor() {
		const g = new BufferGeometry();
		const n = WAVES * (SPOKES + 1) * 3;
		g.setAttribute('position', new BufferAttribute(new Float32Array(n * 3), 3));
		// How far up it, which way round, which wave, and how much light there is.
		g.setAttribute('aOn', new BufferAttribute(new Float32Array(n * 4), 4));
		const index: number[] = [];
		for (let w = 0; w < WAVES; w++)
			for (let s = 0; s < SPOKES; s++)
				for (let v = 0; v < 2; v++) {
					const k = (w * (SPOKES + 1) + s) * 3 + v;
					index.push(k, k + 1, k + 3, k + 3, k + 1, k + 4);
				}
		g.setIndex(index);
		this.mesh = new Mesh(
			g,
			new ShaderMaterial({
				...over,
				side: DoubleSide,
				uniforms: this.uniforms,
				vertexShader: /* glsl */ `
attribute vec4 aOn;
varying vec4 vOn;
void main() {
	vOn = aOn;
	gl_Position = projectionMatrix * viewMatrix * vec4(position, 1.0);
}`,
				fragmentShader: /* glsl */ `
uniform float uDone;
varying vec4 vOn;
void main() {
	float up = vOn.x, wave = vOn.z;
	// Bars of it, as of a note held, broken where they ring.
	float n = 48.0 + wave * 16.0;
	float cell = vOn.y * n;
	float tone = 0.5 + 0.5 * sin(floor(cell) * 1.9 + wave * 2.0) * sin(floor(cell) * 0.7 + uDone * 26.0);
	float light;
	if (up > 1.0) {
		float high = up - 1.0;
		light = step(high, 0.25 + 0.75 * tone) * (1.0 - high * 0.75) * step(0.16, fract(cell));
		light = max(light, step(high, 0.14));
	} else {
		float back = 1.0 - up;
		light = up * up * 0.42 * step(0.3, fract(back * 5.0 + tone * 0.5)) + step(back, 0.07);
	}
	light *= vOn.w;
	light = floor(light * 7.0 + 0.5) / 7.0;
	if (light <= 0.0) discard;
	vec3 tint = mix(mix(vec3(${HOLY[2].join()}), vec3(${HOLY[1].join()}), smoothstep(0.0, 0.5, light)), vec3(${HOLY[0].join()}), smoothstep(0.6, 1.0, light));
	gl_FragColor = vec4(tint * light, light * 0.6);
}`,
			}),
		);
		this.mesh.frustumCulled = this.mesh.visible = false;
	}

	/** Has them start at `foot`. */
	rings(game: Game, foot: Vector3): void {
		this.foot.copy(foot);
		this.stands = STANDS[Number(game.outside)];
		const eye = foot.clone().setY(foot.y + 0.7);
		for (let s = 0; s < SPOKES; s++) {
			const [dx, dz] = [Math.cos((s / SPOKES) * Math.PI * 2), Math.sin((s / SPOKES) * Math.PI * 2)];
			this.ends[s] = game.ground.struck(eye, new Vector3(foot.x + dx * HEARS, eye.y, foot.z + dz * HEARS))?.at.distanceTo(eye) ?? HEARS;
			let y = foot.y;
			for (let b = 0; b <= BANDS; b++) {
				const r = (b / BANDS) * HEARS;
				// What is past a wall is not asked about.
				if (r < this.ends[s] + HEARS / BANDS) y = game.ground.ground({ x: foot.x + dx * r, z: foot.z + dz * r }, 0.1, y + 0.4);
				this.highs[s * (BANDS + 1) + b] = y;
			}
		}
	}

	/** Shows them `t` of their time after they started. */
	at(t: number): void {
		this.mesh.visible = t < 1;
		if (!this.mesh.visible) return;
		this.uniforms.uDone.value = t;
		const { ends, foot, highs } = this;
		const [p, on] = ['position', 'aOn'].map((k) => this.mesh.geometry.getAttribute(k) as BufferAttribute);
		const high = (s: number, r: number) => {
			const b = Math.min(BANDS - 1e-3, (r / HEARS) * BANDS);
			const [i, k] = [Math.floor(b), b % 1];
			return highs[s * (BANDS + 1) + i] * (1 - k) + highs[s * (BANDS + 1) + i + 1] * k;
		};
		for (let w = 0; w < WAVES; w++) {
			const own = (t - w * LAGS) / (1 - (WAVES - 1) * LAGS);
			const r = 0.5 + runs(own) * (HEARS - 0.5);
			const lit = own <= 0 ? 0 : (1 - own) ** 1.1 * (1 - w * 0.22);
			for (let i = 0; i <= SPOKES; i++) {
				const s = i % SPOKES;
				const a = (s / SPOKES) * Math.PI * 2;
				const [dx, dz] = [Math.cos(a), Math.sin(a)];
				const light = r < ends[s] ? lit : 0;
				[Math.max(0.3, r - TRAILS), r, r].forEach((at, v) => {
					const k = (w * (SPOKES + 1) + i) * 3 + v;
					p.setXYZ(k, foot.x + dx * at, high(s, at) + 0.04 + (v === 2 ? this.stands * (1 - 0.4 * own) : 0), foot.z + dz * at);
					on.setXYZW(k, v, i / SPOKES, w, light);
				});
			}
		}
		p.needsUpdate = on.needsUpdate = true;
	}
}

/** Those a call made at `foot` reaches on this page: allies wherever they are, and in the valley the villagers near. */
const hearers = (game: Game, foot: { x: number; z: number }): number[] => [...allied(game).filter((e) => !Enemy[e].fallen), ...(game.outside ? exposed(game).filter((e) => Math.hypot(Enemy[e].at.x - foot.x, Enemy[e].at.z - foot.z) < HEARS) : [])];

class Call implements Look {
	readonly meshes;
	private readonly waves = new Waves();
	private readonly motes = new Motes();
	private t = 1;
	private readonly foot = new Vector3();
	/** Those the sound has yet to come to, and how far off they are, in metres. */
	private waits: { at: Vector3; far: number }[] = [];

	constructor(private readonly game: Game) {
		this.meshes = [this.waves.mesh, this.motes.mesh];
	}

	looses({ foot }: Caster): void {
		this.t = 0;
		this.foot.copy(foot);
		this.waves.rings(this.game, foot);
		const all = [...hearers(this.game, foot).map((e) => Enemy[e].at), ...this.game.fellows];
		this.waits = all.map((at) => ({ at, far: at.distanceTo(foot) })).filter(({ far }) => far > 0.3 && far < HEARS);
	}

	show(dt: number, _: number, __: Caster, ___: number, high: number): Shine | null {
		const { foot, motes, waves } = this;
		motes.update(dt, high);
		if (this.t < 1) this.t = Math.min(1, this.t + dt / RUNS);
		waves.at(this.t);
		if (this.t >= 1) return null;
		const gone = runs(this.t / (1 - (WAVES - 1) * LAGS)) * HEARS;
		this.waits = this.waits.filter(({ at, far }) => {
			if (far > gone) return true;
			for (let i = 0; i < 22; i++) {
				const a = (i / 22) * Math.PI * 2;
				motes.add(new Vector3(at.x + Math.cos(a) * 0.42, at.y + 0.1 + (i % 3) * 0.12, at.z + Math.sin(a) * 0.42), new Vector3(0, 1.5 + (i % 3) * 0.5, 0), 0.7 + 0.3 * Math.random(), 0.014 + 0.012 * Math.random(), HOLY[i % 2]);
			}
			return false;
		});
		return { at: new Vector3(foot.x, foot.y + 1.6, foot.z), reach: 10, tint: HOLY[1], much: 1.5 * (1 - this.t) ** 1.5 };
	}

	dispose(): void {
		for (const { geometry, material } of [this.waves.mesh, this.motes.mesh]) {
			geometry.dispose();
			material.dispose();
		}
	}
}

/** Has someone get over some of their hurt and strike harder for a while. */
function heartens(game: Game, e: number, times = 1): void {
	// The zone keeps how those of the village are.
	if (!(Folk[e] && game.flock)) Enemy[e].heal(STEADIES * times);
	Object.assign(Enemy[e].lent.cuts, { much: HEARTENS, left: LONG });
	// One who fights and has given it up takes heart again.
	if (Folk[e]?.who.fights && Folk[e].fear && !Folk[e].fear.fights) delete Folk[e].fear;
}

/** Those of the camp who come when nobody else can: they stay a while, and go. */
class Camp {
	/** How long until each that was called is there, in seconds. */
	private due: { id: string; left: number }[] = [];
	private all: { e: number; of: Foe; left: number }[] = [];

	constructor(private readonly game: Game) {}

	call(): void {
		this.due = CAMP.map((id, i) => ({ id, left: ANSWERS + i * APART }));
	}

	/** Where they come from, or go to. */
	private edge(): Spot | null {
		const { feet, fray, me } = this.game;
		const ways = function* () {
			for (const a of ROUND) yield fray?.off(me.yaw + Math.PI + a, EDGE) ?? null;
		};
		return unseen(ways(), feet, (at) => sees(this.game, at));
	}

	private comes(id: string): void {
		const { game } = this;
		const { feet, ground, me } = game;
		const at = this.edge() ?? beside(ground, feet, me.yaw, id === CAMP[1]);
		// One who fell at the last call would have the same things on.
		for (const e of allied(game).filter((e) => home(e) === id)) remove(game, e);
		this.strips(id);
		join(game, { id, kind: 'bandit', at, yaw: Math.atan2(feet.x - at.x, feet.z - at.z), gone: 0 });
		const e = allied(game).find((e) => home(e) === id);
		if (e === undefined) return;
		heartens(game, e);
		this.all.push({ e, of: Enemy[e], left: STAYS });
	}

	/** Forgets what they had on, which is nobody's to keep. */
	private strips(...ids: string[]): void {
		const { grids } = this.game.pack.kept;
		for (const k of Object.keys(grids)) if (ids.some((id) => k === id || k.startsWith(`${id}:`))) delete grids[k];
	}

	update(dt: number): void {
		const { game } = this;
		for (const d of this.due) d.left -= dt;
		const [next] = this.due;
		if (next?.left <= 0) {
			this.due.shift();
			// The dungeon is where the camp is.
			if (!game.outside && !company(game).some((e) => home(e) === next.id && !Enemy[e].fallen)) this.comes(next.id);
		}
		if (!this.all.length) return;
		this.all = this.all.filter((a) => {
			const { e, of } = a;
			if (Enemy[e] !== of || !called(e)) return false;
			if (of.fallen) return true;
			a.left -= dt;
			const { fray } = game;
			const leaves = fray?.leaves;
			if (a.left > 0 || !allied(game).includes(e)) return true;
			if (!leaves?.has(e)) {
				// Nobody goes in the middle of a fight.
				if (a.left > -PARTS && fray?.mind(e)?.on != null) return true;
				const to = this.edge();
				if (to) leaves?.set(e, to);
				a.left = to ? 0 : AGAIN;
				return true;
			}
			if (Body[e] && a.left > -PARTS && (sees(game, of.at) || Math.hypot(of.at.x - game.feet.x, of.at.z - game.feet.z) < NEAR)) return true;
			leaves?.delete(e);
			remove(game, e);
			return false;
		});
		if (!this.all.length) this.strips(...CAMP);
	}
}

export const rally: Page<Call> = {
	fills: true,
	stands: false,
	look: (game) => new Call(game),
	does: (game) => {
		const camp = new Camp(game);
		return {
			looses({ foot, power }) {
				const all = hearers(game, foot);
				for (const e of all) heartens(game, e, power);
				for (const e of allied(game)) game.fray?.summon(e);
				const alone = !company(game).some((e) => !Enemy[e].fallen);
				if (alone && !game.outside) camp.call();
				game.rests.rally = all.length || !game.outside ? RESTS : UNHEARD;
			},
			update: (dt) => camp.update(dt),
		};
	},
	given(game, { foot }) {
		const { feet, life } = game;
		if (Math.hypot(feet.x - foot.x, feet.z - foot.z) < HEARS && life.heal(LIFTS)) game.pack.news.push(words('news.healed'));
	},
};
