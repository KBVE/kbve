import { addComponent, query, removeComponent } from 'bitecs';
import { Vector3 } from 'three';
import type { Arch } from '../arch';
import type { Spot } from '../dungeon';
import { GIRTH } from '../foe';
import { Enemy, Hunts, In, Side, here, type Game } from '../game';
import type { Prop } from '../props';
import { apart, company } from './foes';

/** A doorway from its two sides, and the door in it, which stands in the valley. */
export interface Way {
	inner: Arch;
	outer: Arch;
	gate: Prop;
}

/** How far apart the places are that the player is known to have been, in metres, and how many are kept. */
export const CRUMB = 0.6;
const CRUMBS = 60;
/** How near one of those someone must be to go by them, in metres. */
const TRACKS = 4;
/** How fast those who are behind go at most, in metres a second. */
const FAST = 3.8;
/** How far before a doorway they turn in to it, and how far beyond it they go before anywhere else, in metres. */
const BEFORE = 1.9;
const CLEAR = 2;
/** How far before a doorway they wait for the player, and how far to the side, in metres. */
const WAITS = [2.9, 1.2];
/** How far from the player and from each other there must be room for one to come out, in metres. */
const ROOM = [0.85, 0.6];
/** How far before a doorway they wait until there is room beyond it, in metres. */
const HOLDS = 0.65;
/** How long one may take before they are there when nobody looks, and how long at most, in seconds. */
const LATE = [10, 22];
/** How near the doorway the player went through a foe that is after someone must be to come too, in metres. */
const HEELS = 15;
/** How near a shut door one opens it, how long that takes, in metres and seconds, and how high up a hand is put to it. */
const REACH = 0.8;
const PUSHES = 0.45;
const PALM = 1.15;
const CHEST = 1;

/** How far before an opening somewhere is, and how far to the side of its middle. */
export function from(arch: Arch, { x, z }: Spot): { off: number; side: number } {
	const { position, rotation } = arch.mesh;
	const [sin, cos] = [Math.sin(rotation.y), Math.cos(rotation.y)];
	const [dx, dz] = [x - position.x, z - position.z];
	return { off: dx * sin + dz * cos, side: dx * cos - dz * sin };
}

/** Where someone who is to go into an opening walks next: before it first, or they would come at its jambs. */
export function toward(arch: Arch, at: Spot): Spot {
	const { off, side } = from(arch, at);
	return Math.abs(side) < 0.35 ? arch.front(-1) : arch.front(Math.max(BEFORE, off * 0.8));
}

/** How far over or under a place still counts as on the same floor, in metres. */
export const STOREY = 1.2;
/** Where the player has been, and how high that was. */
type Crumb = Spot & { y?: number };

/** Where whoever has lost the player goes next to come after them, by the places `been` they are known to have been, the last of them last; null where none of those is near, on the same floor. `by` is how many places on from the nearest: one keeps to a stair's turns. A later pass is gone by where it is no more than `again` metres further off than the nearest and they are `free` to go there. */
export function onward(been: readonly Crumb[], at: Crumb, by = 2, again = 0, free: (to: Crumb) => boolean = () => true): Crumb | null {
	let [near, least] = [-1, TRACKS];
	const off = been.map((p, i) => {
		if (p.y !== undefined && at.y !== undefined && Math.abs(p.y - at.y) > STOREY) return Infinity;
		const far = Math.hypot(p.x - at.x, p.z - at.z);
		if (far <= least) [near, least] = [i, far];
		return far;
	});
	// By turns the nearest of a way there and of the way back, they would stand between the two.
	for (let i = off.length - 1; again && near >= 0 && i > near; i--) if (off[i] <= least + again && off[i] <= off[i - 1] && off[i] <= (off[i + 1] ?? Infinity) && free(been[i])) near = i;
	return near < 0 ? null : been[Math.min(been.length - 1, near + by)];
}

/** How far apart a line is felt for what stands on it, and how wide, in metres: closer than any wall is thick. */
const FEELS = [0.12, 0.1];
/** Whether nothing stops feet on a straight line. `struck` would not do: to it a house is one box, and nothing to who is within. */
function walks(ground: Game['ground'], a: Required<Crumb>, b: Required<Crumb>): boolean {
	const n = Math.ceil(Math.hypot(b.x - a.x, b.z - a.z) / FEELS[0]);
	for (let k = 1; k < n; k++) {
		const [x, y, z] = [a.x + ((b.x - a.x) * k) / n, a.y + ((b.y - a.y) * k) / n, a.z + ((b.z - a.z) * k) / n];
		const p = { x, z };
		ground.collide(p, FEELS[1], y);
		if (Math.hypot(p.x - x, p.z - z) > 0.01) return false;
	}
	return true;
}

/** Has the player's company come after them through a doorway on their own feet. `send` puts one on its other side. */
export function trail(game: Game, ways: readonly Way[], send: (e: number, at: Spot) => void) {
	const { camera } = game.stage;
	const { feet, warren } = game;
	let way = ways[0];
	/** Where the player has been in this place, and where they went before they left the other. */
	let [been, gone]: [Crumb[], Crumb[]] = [[], []];
	const late = new Map<number, number>();
	const pushes = new Map<number, number>();

	/** Puts a hand to a shut door that is on someone's way, and opens it. */
	function opens(e: number, to: Spot, dt: number): void {
		const foe = Enemy[e];
		const gate = ways.map((w) => w.gate).find((g) => !warren.swung(g) && Math.hypot(foe.at.x - g.x, foe.at.z - g.z) < REACH && (foe.at.x - g.x) * (to.x - g.x) < 0);
		if (!gate) return void pushes.delete(e);
		const t = (pushes.get(e) ?? 0) + dt;
		pushes.set(e, t);
		foe.grab(new Vector3(gate.x, foe.at.y + PALM, foe.at.z), Math.min(1, t / PUSHES));
		if (t >= PUSHES) warren.push(gate, foe.at);
	}

	function rests(e: number): void {
		removeComponent(game.ecs, e, Hunts);
		delete Hunts[e];
	}

	function walk(e: number, to: Spot, dt: number): void {
		const { at } = Enemy[e];
		const go = new Vector3(to.x - at.x, 0, to.z - at.z);
		Enemy[e].walk(go.length() > 0.1 ? go.normalize() : null, FAST);
		if (In[e] === 'valley') opens(e, to, dt);
	}

	return {
		/** The player has gone through one. */
		through(by: Way): void {
			const now = here(game);
			const left = now === 'valley' ? by.inner : by.outer;
			for (const e of query(game.ecs, [Hunts])) if (In[e] === now) rests(e);
			for (const e of query(game.ecs, [Enemy, Side, In])) {
				const foe = Enemy[e];
				if (In[e] === now || Side[e] !== 'foe' || foe.fallen || (game.fray?.mind(e)?.on ?? null) === null || left.far(foe.at) > HEELS) continue;
				addComponent(game.ecs, e, Hunts);
				Hunts[e] = true;
			}
			way = by;
			[been, gone] = [[], been];
			late.clear();
		},
		opens,
		after: (at: Crumb, by?: number, again?: number): Crumb | null => onward(been, at, by, again, (to) => walks(game.ground, { y: feet.y, ...at }, { y: feet.y, ...to })),
		/** Where the player last was that is `far` from where they are now and on the same floor. */
		lately: (far: number): Crumb | null => [...been].reverse().find((p) => Math.hypot(p.x - feet.x, p.z - feet.z) > far && Math.abs((p.y ?? feet.y) - feet.y) < STOREY / 2) ?? null,
		/** The way out for someone who stands in a doorway of the valley, or null. */
		out(at: Spot): Spot | null {
			const own = ways.find((w) => {
				const { off, side } = from(w.outer, at);
				return off > -0.5 && off < CLEAR - 0.3 && Math.abs(side) < 1;
			});
			return own && from(own.outer, feet).off > CLEAR ? own.outer.front(CLEAR) : null;
		},
		/** Where someone waits while the player stands in a doorway of the valley, to one side of the way out, or null. */
		waits(right: boolean): Spot | null {
			const own = ways.find((w) => {
				const { off, side } = from(w.outer, feet);
				return off > -0.5 && off < BEFORE && Math.abs(side) < 1;
			});
			if (!own) return null;
			const { x, z } = own.outer.front(WAITS[0]);
			const { y } = own.outer.mesh.rotation;
			const side = right ? WAITS[1] : -WAITS[1];
			return { x: x + Math.cos(y) * side, z: z - Math.sin(y) * side };
		},
		run(dt: number): void {
			const last = been.at(-1);
			if (!last || Math.hypot(last.x - feet.x, last.z - feet.z) > CRUMB) been.push({ x: feet.x, y: feet.y, z: feet.z });
			if (been.length > CRUMBS) been.shift();
			if (!dt) return;
			const all = [...company(game), ...query(game.ecs, [Hunts])].filter((e) => Enemy[e] && !Enemy[e].fallen);
			const behind = all.filter((e) => In[e] !== here(game));
			if (!behind.length) return;
			apart(behind.map((e) => Enemy[e].at));
			const [own, to] = here(game) === 'valley' ? [way.inner, way.outer] : [way.outer, way.inner];
			const spot = to.front(0.3);
			const free = Math.hypot(feet.x - spot.x, feet.z - spot.z) > ROOM[0] && all.every((e) => In[e] !== here(game) || Math.hypot(Enemy[e].at.x - spot.x, Enemy[e].at.z - spot.z) > ROOM[1]);
			const look = camera.getWorldDirection(new Vector3());
			const seen = new Vector3(spot.x - camera.position.x, 0, spot.z - camera.position.z).normalize().dot(look) > 0.4;
			let sent = false;
			for (const e of behind) {
				const foe = Enemy[e];
				const ground = game.lies[In[e]].ground;
				const t = (late.get(e) ?? 0) + dt;
				late.set(e, t);
				let next = toward(own, foe.at);
				// Nearer, they would be seen cut open by it.
				const waits = !free && from(own, foe.at).off < HOLDS + 0.3;
				if (waits) next = own.front(HOLDS);
				const eye = foe.at.clone().setY(foe.at.y + CHEST);
				const clear = (p: Spot) => !ground.struck(eye, new Vector3(p.x, ground.ground(p, GIRTH, foe.at.y + CHEST) + CHEST, p.z));
				// What is beyond the opening is the wall.
				const before = from(own, next).off < 0 ? own.front(0.1) : next;
				if (from(own, foe.at).off > CLEAR && !clear(before)) next = [...gone].reverse().find(clear) ?? next;
				const way = new Vector3(next.x - foe.at.x, 0, next.z - foe.at.z).normalize().multiplyScalar(FAST * dt);
				const there = (!waits && own.takes(foe.at, way)) || from(own, foe.at).off < 0.12;
				if (!sent && free && (there || t > LATE[seen ? 1 : 0])) {
					sent = true;
					late.delete(e);
					pushes.delete(e);
					send(e, there ? own.map(foe.at, to).at : spot);
					rests(e);
					continue;
				}
				if (!there) walk(e, next, dt);
				foe.update(dt, camera.position);
				foe.figure.visible = true;
			}
		},
	};
}
