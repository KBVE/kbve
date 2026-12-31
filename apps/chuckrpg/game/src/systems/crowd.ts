import { Vector3, type Object3D } from 'three';
import { Bulk, Hide, Side, bulks, type Game } from '../game';
import type { Solid } from '../ways';

/** How much nearer that is, in metres. */
const GIVES = 0.12;

/** How wide a horse's body is each way, and how far it goes ahead and behind of its middle beyond that, in metres. */
export const HORSE = { r: 0.4, long: 0.7 };

type Of = (typeof Bulk)[number];
const [p, q] = [new Vector3(), new Vector3()];

/** The point of what it takes up nearest to `to`: along its length, if it has one. */
export function core({ at, long = 0, yaw = 0 }: Of, to: { x: number; z: number }, out = new Vector3()): Vector3 {
	const [dx, dz] = [Math.sin(yaw), Math.cos(yaw)];
	const k = Math.max(-long, Math.min(long, (to.x - at.x) * dx + (to.z - at.z) * dz));
	return out.set(at.x + dx * k, at.y, at.z + dz * k);
}

/** Pushes whatever takes up room out of each other, the lighter the further. */
export function crowd(all: Of[]): void {
	for (let i = 0; i < all.length; i++) {
		const a = all[i];
		for (let j = i + 1; j < all.length; j++) {
			const b = all[j];
			const most = a.r + (a.long ?? 0) + b.r + (b.long ?? 0);
			if (Math.abs(a.at.x - b.at.x) > most || Math.abs(a.at.z - b.at.z) > most) continue;
			core(b, core(a, b.at, p), q);
			core(a, q, p);
			const [x, z] = [q.x - p.x, q.z - p.z];
			const far = Math.hypot(x, z);
			const over = a.r + b.r - far;
			if (over <= 0 || Math.abs(a.at.y - b.at.y) > 1) continue;
			const [dx, dz] = far > 1e-6 ? [x / far, z / far] : [1, 0];
			const share = b.weight / (a.weight + b.weight);
			a.at.x -= dx * over * share;
			a.at.z -= dz * over * share;
			b.at.x += dx * over * (1 - share);
			b.at.z += dz * over * (1 - share);
		}
	}
}

/** What holds the player back where they stand: all that takes up room but their allies and what they sit on, as the point of it nearest them. One who walks comes nearer to another player than one who stands lets them, so that neither can shut the other in. */
export const blocks = (game: Game, { x, z }: { x: number; z: number }, still = false): { x: number; y: number; z: number; r: number }[] =>
	bulks(game)
		.filter((e) => Side[e] !== 'ally' && !Bulk[e].under)
		.map((e) => {
			const { x: bx, y, z: bz } = core(Bulk[e], { x, z });
			return { x: bx, y, z: bz, r: Bulk[e].r - (Bulk[e].gives && !still ? GIVES : 0) };
		});

/** What those who find their way go round: all that takes up room and is not one of them, nor of `but`. */
export const obstacles = (game: Game, but: readonly number[] = []): Solid[] =>
	bulks(game)
		.filter((e) => Side[e] === undefined && !but.includes(e))
		.map((e) => {
			const { at, r, long = 0, yaw = 0 } = Bulk[e];
			const [dx, dz] = [Math.sin(yaw) * long, Math.cos(yaw) * long];
			return { a: { x: at.x - dx, z: at.z - dz }, b: { x: at.x + dx, z: at.z + dz }, r };
		});

/** Where along `from` to `to` it first goes into a hide, and which, and the bone nearest there. */
/** Which of `bones` is nearest `at`. */
function nearest(bones: Object3D[], at: Vector3): Object3D {
	let [bone, far] = [bones[0], Infinity];
	for (const o of bones) {
		const d = o.getWorldPosition(q).distanceTo(at);
		if (d < far) [bone, far] = [o, d];
	}
	return bone;
}

export function hidden(game: Game, from: Vector3, to: Vector3): { e: number; at: Vector3; bone: Object3D } | null {
	const steps = Math.max(1, Math.ceil(from.distanceTo(to) / 0.08));
	let best: { e: number; at: Vector3; bone: Object3D } | null = null;
	let least = Infinity;
	for (const e of bulks(game)) {
		const hide = Hide[e];
		if (!hide) continue;
		const b = Bulk[e];
		for (let i = 0; i <= steps && i < least; i++) {
			const at = from.clone().lerp(to, i / steps);
			const near = core(b, at, p);
			if (Math.hypot(at.x - near.x, at.z - near.z) > b.r || at.y < b.at.y + hide.low || at.y > b.at.y + hide.high) continue;
			const bone = hide.within ? hide.within(at) : nearest(hide.bones, at);
			// Where it knows its own flesh, only that is struck.
			if (!bone) continue;
			[best, least] = [{ e, at, bone }, i];
		}
	}
	return best;
}
