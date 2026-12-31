import { Vector3 } from 'three';
import type { Glow } from '../brands';
import { SPAN, detour, nearest, type Torch } from '../dungeon';
import type { Game, System } from '../game';
import { Glimmer } from '../glimmer';
import { SPELL, TORCH, scene as shared } from '../psx';
import { floorOf } from '../stairs';

/** How far a torch lights, and where the dark begins and is whole, in metres; and how much further each goes in a great hall. */
const REACH = [12.5, 3];
/** The same for the fire that hangs in one, and how much brighter it is. */
const HUNG = [12.5, 18];
const BRIGHT = 1.9;
/** How far one that is carried or thrown lights, how brightly, and how each flickers. Those have the last lamps; and how far off one still has its own, in metres. */
const HELD = { reach: 13, bright: 1.1 };
const OWN = [{ x: 0.4, z: 0.9 }, { x: 1.7, z: 0.2 }];
const ABOUT = 15;
/** The same for a candle. Only the nearest has one, when nothing else that goes about needs it. */
const CLOSE = 7;
/** How near a light must be to one that is gone to be the same torch in another's hand, in metres. */
const SAME = 2.4;
const DARK = [[8, 3], [23, 8]];
/** How much there is to see by in a cave where no fire is, beside the halls, and how fast that comes and goes. */
const DIM = 0.82;
const FADES = 1.2;

/** The torches: their flames, and the lamps of those nearest the player. */
export function torches(game: Game): System {
	const { chambers, feet, warren } = game;
	// Eased, so that no torch is seen to jump as the way to it opens or closes.
	const behind = new WeakMap<Torch, number>();
	const slots: ({ fire: Glow; level: number } | null)[] = OWN.map(() => null);

	/** Gives the nearest of the fires that go about a lamp each, and eases them in and out. */
	function rove(dt: number): void {
		const { torch } = game;
		const far = (f: Glow) => Math.hypot(f.at.x - feet.x, f.at.z - feet.z);
		const [candle] = chambers.candles().filter((f) => far(f) < CLOSE).sort((a, b) => far(a) - far(b));
		const fires = candle ? [...game.fires, candle] : game.fires;
		const after = (f: Glow) => far(f) + (f.small ? ABOUT * 2 : f.yields ? ABOUT : 0);
		const want = fires.filter((f) => f.lit > 0 && far(f) < ABOUT).sort((a, b) => after(a) - after(b)).slice(0, slots.length);
		const has = (f: Glow) => slots.some((s) => s?.fire === f);
		for (const s of slots) {
			if (!s || fires.includes(s.fire) || (torch.snaps && s.fire === torch)) continue;
			s.fire = want.find((f) => !has(f) && f.at.distanceTo(s.fire.at) < SAME) ?? s.fire;
		}
		for (const f of want) {
			const free = has(f) ? -1 : slots.indexOf(null);
			if (free >= 0) slots[free] = { fire: f, level: 0 };
		}
		slots.forEach((s, i) => {
			if (!s) return;
			const to = want.includes(s.fire) ? s.fire.lit : 0;
			s.level = torch.snaps && s.fire === torch ? to : s.level + Math.min(dt * 4, Math.max(-dt * 4, to - s.level));
			if (s.level <= 0 && !to) slots[i] = null;
		});
		torch.snaps = false;
	}

	const glimmer = new Glimmer(warren.open, (by, reach) => warren.props(by, reach).filter((p) => p.kind === 'door').map((p) => ({ x: p.x, z: p.z, shut: () => warren.standing(p) && !warren.swung(p) })));
	shared.uGlimmer.value = glimmer.map;
	const ambient = shared.uAmbient.value.clone();
	let dim = 0;
	const air = new Vector3(1, 1, 1);
	const own = new Vector3();

	return (dt, now) => {
		const floor = floorOf(Math.floor(feet.x / SPAN));
		dim += ((floor.dim ? 1 : 0) - dim) * (1 - Math.exp(-dt * FADES));
		air.lerp(own.set(...(floor.air ?? [1, 1, 1])), 1 - Math.exp(-dt * FADES));
		const { r, g, b } = ambient;
		shared.uAmbient.value.setRGB(r * air.x, g * air.y, b * air.z).multiplyScalar(1 - (1 - DIM) * dim);
		const flicker = (at: { x: number; z: number }) => 0.85 + 0.15 * Math.sin(now * 11 + at.x * 2.1) * Math.sin(now * 7.3 + at.z);
		chambers.burn();
		chambers.flutter(now);
		const all = warren.torches(feet);
		const round = detour(warren.open, feet);
		for (const t of all) {
			const to = round(t);
			const from = behind.get(t) ?? to;
			behind.set(t, from + (to - from) * (1 - Math.exp(-dt * 4)));
		}
		const lit = nearest(all, feet, SPELL, (t) => behind.get(t)!);
		game.lit = lit;
		rove(dt);
		// The furthest on a wall gives up its lamp before another has it.
		const fewer = slots.map((own, i) => ({ much: Math.min(1, (own?.level ?? 0) * 2), lit: own ? nearest(all, feet, SPELL - 1 - i, (t) => behind.get(t)!) : [] }));
		const { flare } = game;
		shared.uFogRange.value.set(DARK[0][0] + DARK[0][1] * flare, DARK[1][0] + DARK[1][1] * flare);
		const left = new Map<Torch, number>();
		for (let i = 0; i < SPELL; i++) {
			const shown = fewer.reduce((b, { much, lit }) => b + ((lit[i]?.bright ?? 0) - b) * much, lit[i]?.bright ?? 0);
			const { torch } = lit[i] ?? { torch: { x: 0, y: 0, z: 0, hangs: false } };
			if (lit[i]) left.set(lit[i].torch, 1 - shown);
			const [reach, more] = torch.hangs ? HUNG : REACH;
			shared.uLamps.value[i].set(torch.x, torch.y, torch.z, reach + more * flare);
			shared.uLampColors.value[i].copy(TORCH).multiplyScalar(shown * flicker(torch) * (torch.hangs ? BRIGHT : 1));
		}
		glimmer.update(feet, all.map((t) => ({ torch: t, left: left.get(t) ?? 1, bright: flicker(t) * (t.hangs ? BRIGHT : 1) })), shared.uGlimmerAt.value);
		slots.forEach((own, i) => {
			if (!own || own.level <= 0.5) return;
			const { at, small = 1, tint = TORCH } = own.fire;
			shared.uLamps.value[SPELL - 1 - i].set(at.x, at.y, at.z, HELD.reach * Math.sqrt(small));
			shared.uLampColors.value[SPELL - 1 - i].copy(tint).multiplyScalar((own.level * 2 - 1) * HELD.bright * small * flicker(OWN[i]));
		});
	};
}
