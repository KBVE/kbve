import { Vector3, type Scene } from 'three';
import type { Threat } from '../bird';
import { heavens } from '../day';
import { KINDS, fowl, heads, live, round, type Fowl, type Kind, type Land, type Name, type Round } from '../fowl';
import type { Game, System } from '../game';
import PLANS from '../houses.json';
import { settles } from '../resting';
import { HAMLET, TARN, floor, flooded, footing, height, road, shore } from '../valley';
import { View, toured } from '../view';
import { clear, clears, free } from './birds';
import { housed } from './insects';
import { Puppet, animal, type Model } from './puppet';
import { RINGS } from './tarn';

/** How far from the player the village's birds come, and past what they are taken away once unseen, in metres. */
const COMES = [12, 30] as const;
const GOES = 50;
/** How near the player is to the middle of the tarn for its birds to be there, and past what they are gone once unseen, in metres. */
const TARNS = [85, 105] as const;
/** Past these, in metres, one on the ground, one round the roofs and the eagle are not drawn; up to the last any throws a shadow. */
const SEEN = { near: 85, round: 90, eagle: 170 };
const SHADES = 14;
/** Past this, in metres, its body moves every other frame. */
const HALF = 14;
/** How near a house a sparrow keeps, how far a flight takes them, and how far from whoever scares them that ends, in metres. */
const EAVES = 13;
const FLIES = { sparrow: [5, 22], tarn: [8, 40] } as const;
const CLEAR = 14;
/** How often their way is looked at for what is in it, in metres. */
const FINE = 0.25;
/** Which of the tarn's birds are on the bank as well, and how far up that, in metres. */
const BANK = { duck: 1.5, seagull: 4, stork: 3 } as const;
/** From how much of the night on the birds of the day are gone, 0 to 1. */
const DUSK = 0.4;
/** How many swallows go round the roofs of the village, how near that the player is, and how far over them they stay, in metres. */
const SWALLOWS = 5;
const VILLAGE = { z: [47, 133], near: 75, gone: 115, over: 1 } as const;
/** How high over the ground the eagle goes round, how wide, and past what it is left behind, in metres. */
const EAGLE = { high: 26, wide: 34, gone: 215 };
/** How far one swims between two rings, in metres, and up to where those are seen. */
const RIPPLES = 0.9;
const RIPPLED = 18;

const random = Math.random;
const draw = ([least, most]: readonly [number, number]) => least + (most - least) * random();
const at = new Vector3();
const ground = (x: number, z: number) => footing.ground(at.set(x, 0, z), 0, -Infinity);
/** Houses the sparrows and swallows are about: those of the village by the road. */
const homes = HAMLET.map((h, i) => ({ ...h.block, i })).filter(({ x, z }) => z > VILLAGE.z[0] - 10 && z < VILLAGE.z[1] + 10 && Math.abs(x - road(z)) < 30);

/** Whether nothing stands in the water at a place. */
function bare(x: number, z: number): boolean {
	at.set(x, ground(x, z), z);
	footing.collide(at, 0.15);
	return Math.abs(at.x - x) + Math.abs(at.z - z) < 1e-6;
}
/** Whether one that flies low can be over a place: water is no hindrance to it. */
const passes = (x: number, z: number) => (flooded(x, z) > 0 ? bare(x, z) : free(x, z));

/** Whether one of a kind can be at a place. */
export function fits(name: Name, x: number, z: number): boolean {
	if (name === 'sparrow') return homes.some((h) => Math.hypot(h.x - x, h.z - z) < EAVES + Math.max(h.w, h.d) / 2) && !housed(x, z) && free(x, z);
	const { swims, wades } = KINDS[name];
	const deep = flooded(x, z);
	if (deep > 0) return (deep <= wades || swims > 0) && bare(x, z);
	return shore(x, z) < BANK[name] && free(x, z);
}

/** Somewhere for one to be, or null. */
export function place(name: Name, about: { x: number; z: number }, far: readonly [number, number], dice = random): { x: number; z: number } | null {
	for (let i = 0; i < 12; i++) {
		const [a, r] = [dice() * Math.PI * 2, far[0] + (far[1] - far[0]) * dice()];
		const [x, z] = [about.x + Math.cos(a) * r, about.z + Math.sin(a) * r];
		if (fits(name, x, z)) return { x, z };
	}
	return null;
}
/** Somewhere about the tarn: a stork by its edge, the rest wherever they can be. */
function mere(name: Name): { x: number; z: number } | null {
	for (let i = 0; i < 12; i++) {
		const [a, r] = [random() * Math.PI * 2, name === 'stork' ? 0.9 + random() * 0.2 : Math.sqrt(random())];
		const [x, z] = [TARN.x + Math.cos(a) * r * TARN.wide, TARN.z + Math.sin(a) * r * TARN.long];
		if (fits(name, x, z)) return { x, z };
	}
	return null;
}

export const land = (name: Name): Land => ({
	ground,
	deep: flooded,
	fits: (x, z) => fits(name, x, z),
	goal(from, threat) {
		for (let i = 0; i < 4; i++) {
			const to = name === 'sparrow' ? place(name, from, FLIES.sparrow) : mere(name);
			if (!to || (threat && Math.hypot(to.x - threat.x, to.z - threat.z) < CLEAR)) continue;
			if (clear(from, { ...to, y: ground(to.x, to.z) + flooded(to.x, to.z) }, passes, FINE)) return to;
		}
		return null;
	},
	clears: (trip) => clears(trip, passes, FINE),
});

/** Round which roofs a swallow goes: over the highest of those its way comes to. */
export function roofs(dice = random): Round {
	const home = homes[Math.floor(dice() * homes.length)];
	const wide = 7 + dice() * 5;
	const top = Math.max(...HAMLET.flatMap(({ house, block: b }, i) => (Math.hypot(b.x - home.x, b.z - home.z) < wide * 1.7 + Math.hypot(b.w, b.d) / 2 ? [floor(i) + PLANS[house].high] : [])));
	return { x: home.x, z: home.z, low: top + VILLAGE.over, wide, rises: 3.5, bends: 0.8, speed: 8 + dice() * 2, phase: dice() * Math.PI * 2 };
}
/** Round what the eagle goes: well over all the ground its way comes to. */
export function soars(x: number, z: number, dice = random): Round {
	let top = -Infinity;
	for (let a = 0; a < 16; a++) for (const r of [0, 0.6, 1.1]) top = Math.max(top, height(x + Math.cos((a / 8) * Math.PI) * EAGLE.wide * r, z + Math.sin((a / 8) * Math.PI) * EAGLE.wide * r));
	return { x, z, low: top + EAGLE.high, wide: EAGLE.wide, rises: 6, bends: 0.2, speed: 8, phase: dice() * Math.PI * 2 };
}

interface Bird {
	name: Name;
	b: Fowl;
	body: Puppet;
	rang: { x: number; z: number };
	/** How much of the water's bobbing it has, 0 to 1. */
	bobs: number;
	phase: number;
}
interface Soarer {
	name: 'swallow' | 'eagle';
	r: Round;
	body: Puppet;
	t: number;
}

/** Sparrows and swallows about the village, ducks, seagulls and storks on the tarn, and an eagle over the valley, all by day but those on the water. */
export function fowls(game: Game, scene: Scene): System {
	const { feet } = game;
	const { camera } = game.stage;
	const view = new View(camera);
	const models = new Map<string, Model | null>();
	const walkers: Bird[] = [];
	const soarers: Soarer[] = [];
	const lands = Object.fromEntries(Object.keys(KINDS).map((n) => [n, land(n as Name)])) as Record<Name, Land>;
	const last = new Vector3();
	const look = new Vector3();
	let first = true;
	let entered = false;
	let ticks = 0;
	/** How long it has gone on, without the time the game stood still. */
	let time = 0;

	/** A model once it is there; it is asked for when it is first wanted. */
	function model(name: string): Model | null {
		if (!models.has(name)) {
			models.set(name, null);
			void animal(name, new Vector3()).then(
				(m) => models.set(name, m),
				(e) => console.warn(`no ${name}`, e),
			);
		}
		return models.get(name)!;
	}
	const hidden = (x: number, y: number, z: number, far: number) => !view.has(look.set(x, y, z), 2) || camera.position.distanceTo(look) > far;

	function puppet(m: Model, clip: string): Puppet {
		const body = new Puppet(m, clip);
		scene.add(settles(body.root));
		return body;
	}
	/** Has one more of those there should be come, where nobody sees it: at most one a frame, as finding it a place is work. */
	function comes(name: Name, anew: boolean): void {
		const of: Kind = KINDS[name];
		if (walkers.filter((w) => w.name === name).length >= of.count) return;
		const m = model(name);
		const to = m && (name === 'sparrow' ? place(name, feet, COMES) : mere(name));
		if (!m || !to || (!anew && !hidden(to.x, ground(to.x, to.z), to.z, SEEN.near))) return;
		const b = fowl(of, to, lands[name], random);
		walkers.push({ name, b, body: puppet(m, 'idle'), rang: { ...to }, bobs: 0, phase: random() * 9 });
	}
	function drop(all: { body: Puppet }[], i: number): void {
		all[i].body.dispose();
		all.splice(i, 1);
	}

	return (dt, now) => {
		ticks++;
		time += dt;
		view.look(toured(game));
		const jumped = first ? Infinity : Math.hypot(feet.x - last.x, feet.z - last.z);
		const threat: Threat = { x: feet.x, z: feet.z, speed: first ? 0 : jumped / (dt || 1) };
		// Someone who has just come finds them there.
		entered ||= game.awake;
		const anew = jumped > GOES || !entered;
		last.copy(feet);
		first = false;
		const day = heavens.uNight.value < DUSK;
		const tarn = Math.hypot(feet.x - TARN.x, feet.z - TARN.z);
		const village = Math.max(VILLAGE.z[0] - feet.z, feet.z - VILLAGE.z[1], Math.abs(feet.x - road(feet.z)) - 30);

		const wants: Name[] = [...(day && village < COMES[1] ? (['sparrow'] as const) : []), ...(tarn < TARNS[0] ? (['duck', 'seagull', 'stork'] as const) : [])];
		if (wants.length) comes(wants[ticks % wants.length], anew);
		if (day && village < VILLAGE.near && soarers.filter((s) => s.name === 'swallow').length < SWALLOWS) {
			const m = model('swallow');
			const r = m && roofs();
			const p = r && round(r, 0);
			if (r && p && (anew || hidden(p.x, p.y, p.z, SEEN.round))) soarers.push({ name: 'swallow', r, t: 0, body: puppet(m, 'fly') });
		}
		if (day && !soarers.some((s) => s.name === 'eagle')) {
			const m = model('eagle');
			const a = random() * Math.PI * 2;
			const r = m && soars(feet.x + Math.cos(a) * 60, feet.z + Math.sin(a) * 60);
			const p = r && round(r, 0);
			if (r && p && (anew || hidden(p.x, p.y, p.z, SEEN.eagle))) soarers.push({ name: 'eagle', r, t: 0, body: puppet(m, 'glide') });
		}

		for (let i = walkers.length - 1; i >= 0; i--) {
			const w = walkers[i];
			const { name, b, body, rang } = w;
			const far = Math.hypot(b.x - feet.x, b.z - feet.z);
			const done = name === 'sparrow' ? far > GOES || !day : tarn > TARNS[1];
			if (done && hidden(b.x, b.y, b.z, SEEN.near)) {
				drop(walkers, i);
				continue;
			}
			live(b, dt, lands[name], random, threat);
			const { root } = body;
			root.position.set(b.x, b.y, b.z);
			root.rotation.set(b.pitch, b.yaw, b.bank);
			const afloat = b.mode !== 'fly' && b.of.swims > 0 && flooded(b.x, b.z) > b.of.wades;
			w.bobs += (+afloat - w.bobs) * (1 - Math.exp(-dt * 6));
			root.position.y += w.bobs * 0.012 * Math.sin(time * 1.9 + w.phase);
			if (afloat && far < RIPPLED && Math.hypot(b.x - rang.x, b.z - rang.z) > RIPPLES) {
				RINGS.add(b, now, 0.5);
				[rang.x, rang.z] = [b.x, b.z];
			}
			const away = camera.position.distanceTo(root.position);
			root.visible = away < SEEN.near && view.has(root.position, 1.5);
			body.casts = away < SHADES;
			body.owed += dt;
			if (!root.visible || (away > HALF && (ticks + i) % 2)) continue;
			body.play(b.clip, Math.min(body.owed, 0.1), b.rate);
			body.owed = 0;
		}
		for (let i = soarers.length - 1; i >= 0; i--) {
			const s = soarers[i];
			const { body, name, r } = s;
			s.t += dt;
			const p = round(r, s.t);
			const far = Math.hypot(r.x - feet.x, r.z - feet.z);
			const seen = name === 'eagle' ? SEEN.eagle : SEEN.round;
			const done = !day || (name === 'eagle' ? far > EAGLE.gone : village > VILLAGE.gone);
			if (done && hidden(p.x, p.y, p.z, seen)) {
				drop(soarers, i);
				continue;
			}
			const { root } = body;
			root.position.set(p.x, p.y, p.z);
			const away = camera.position.distanceTo(root.position);
			root.visible = away < seen && view.has(root.position, 2);
			body.owed += dt;
			if (!root.visible) continue;
			const h = heads(r, s.t);
			root.rotation.set(h.pitch, h.yaw, h.bank);
			const beat = Math.sin(s.t * (name === 'eagle' ? 0.45 : 1.9) + r.phase * 5);
			const flaps = name === 'eagle' ? beat > 0.8 : beat > -0.2 || h.pitch < -0.1;
			body.play(flaps ? 'fly' : 'glide', Math.min(body.owed, 0.1), flaps ? (name === 'eagle' ? 0.9 : 2.8) : 1);
			body.owed = 0;
		}
	};
}
