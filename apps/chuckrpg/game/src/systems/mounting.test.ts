// First, as it stands in for the loader that the horses take.
import { DT, valley, type At } from './valley.fixture';
import { AnimationClip, Mesh, Scene, Texture, Vector3, type MeshStandardMaterial } from 'three';
import { readFileSync } from 'node:fs';
import { MeshoptDecoder } from 'three/addons/libs/meshopt_decoder.module.js';
import { expect, it, vi } from 'vitest';
import { inside } from '../closing';
import { GIRTH } from '../foe';
import { Bulk, type Game } from '../game';
import { DOORS } from '../doorways';
import { clear, unhoused } from '../horse';
import { goes } from '../online/band';
import { raised, struck, take, build } from '../outdoors';
import { turns } from '../search';
import { STEEPEST } from '../slope';
import { HAMLET, footing } from '../valley';
import { horses } from './horses';

type Spot = { x: number; z: number };
const on = ({ x, z }: Spot): At => ({ x, y: footing.ground({ x, z } as never, GIRTH, 1000), z });
const far = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.z - b.z);
const facing = (from: Spot, to: Spot) => Math.atan2(from.x - to.x, from.z - to.z);

/** The player gets up on a horse at `mine`, with companions at `own` and a horse for each at `theirs`. */
async function called(own: Spot[], theirs: (Spot & { yaw?: number })[], mine: Spot & { yaw?: number }, yaw = 0) {
	const it = await valley(12, on(mine), own.map(on));
	const { allies, game, frame } = it;
	for (const { e, foe } of allies) Bulk[e] = { at: foe.at, r: 0.3, tall: 1.8, weight: 1, yaw: 0 } as never;
	const clip = new AnimationClip('any', 1, []);
	Object.assign(game, { figures: { clip: () => clip }, keys: new Set(), mounts: false, shield: { sheathed: true } });
	Object.assign(game.pack.kept, { worn: { by_slot: {} } });
	const horsed = [mine, ...theirs].map((at, own) => ({ own, at, yaw: at.yaw ?? yaw, post: at, health: 100, content: 0.8 }));
	Object.assign(game.resumes!.outside!, { horses: horsed });
	Object.assign(game, { ground: footing, struck });
	const herd = horses(game, new Scene());
	herd(DT, 0);
	await new Promise((done) => setTimeout(done, 20));
	const horse = (own: number) => game.herd.find((h) => h.own === own)!;
	const { camera } = game.stage;
	let [mounts, now] = [false, 0];
	/** When each was up, and by the player on their horse; the longest way they went in one frame on their feet; how far from their horse they sat at most; and how often they set out for their horse. */
	const told = allies.map(() => ({ up: Infinity, by: Infinity, leapt: 0, off: 0, sent: 0 }));
	const run = (seconds: number, looks?: () => number) => {
		for (let t = 0; t < seconds; t += DT, now += DT) {
			turns.frame();
			const was = allies.map(({ e, foe }) => ({ at: foe.at.clone(), sent: game.astride.has(e) }));
			if (looks) {
				camera.rotation.set(0, looks(), 0);
				camera.updateMatrixWorld();
			}
			herd(DT, 0);
			if (!mounts && game.steed) mounts = game.mounts = true;
			if (game.rides) Object.assign(game.feet, { x: horse(0).x, z: horse(0).z });
			frame();
			allies.forEach(({ e, foe }, n) => {
				const its = told[n];
				its.sent += Number(game.astride.has(e) && !was[n].sent);
				if (foe.seat?.much !== 1) return void (its.leapt = Math.max(its.leapt, far(foe.at, was[n].at)));
				its.up = Math.min(its.up, now);
				const root = foe.seat.horse!;
				const spine = root.getObjectByName('spine_02_x')!.getWorldPosition(new Vector3());
				its.off = Math.max(its.off, far(root.position, horse(n + 1)), far(foe.at, spine));
				if (far(foe.at, game.feet) < 6) its.by = Math.min(its.by, now);
			});
		}
		return told;
	};
	return { ...it, horse, run, told };
}

/** Within the great house by its back wall, as a fight had left them in a play, and their horses beyond it. */
const HIDDEN = [{ x: 14.4, z: 120.6 }, { x: 14.4, z: 120.2 }];
const HORSES = [{ x: 27.6, z: 134.2 }, { x: 31, z: 135.7 }];
const MINE = { x: 3.3, z: 132.9 };
const west = () => Math.PI / 2;

/** A place by the hamlet with open ground for 90 m, and which way that is. */
const [OPEN, AWAY] = Array.from({ length: 400 }, (_, k): Spot => ({ x: -40 + (k % 20) * 5, z: 100 + Math.floor(k / 20) * 5 }))
	.flatMap((p) => Array.from({ length: 16 }, (_, k): [Spot, number] => [p, (k * Math.PI) / 8]))
	.find(([p, yaw]) => clear(p, { x: p.x + Math.sin(yaw) * 90, z: p.z + Math.cos(yaw) * 90 }, STEEPEST))!;
const ahead = () => AWAY - Math.PI;

it.each([
	['by the houses', HORSES, MINE],
	['gone on', HORSES, { x: -16.9, z: 155.7 }],
	['by the houses, with the horses side by side', [HORSES[0], { x: 30.2, z: 134.2 }], MINE],
])('has companions within a house, which holds them off from their horses, up and by the player who is %s', async (_, theirs, mine) => {
	const { allies, game, horse, run } = await called(HIDDEN, theirs, mine);
	let apart = Infinity;
	const told = run(75, () => {
		if (allies.every(({ foe }) => foe.seat?.much === 1)) apart = Math.min(apart, far(allies[0].foe.at, allies[1].foe.at));
		return west();
	});
	for (const { up, by, off } of told) {
		expect(up).toBeLessThan(20);
		expect(by).toBeLessThan(60);
		expect(off).toBeLessThan(0.6);
	}
	expect(apart).toBeGreaterThan(0.6);
	expect(game.herd.filter((h) => h.own !== undefined)).toHaveLength(3);
});

it('has one who is far from their horse in the hamlet get up on it', async () => {
	const { run } = await called([{ x: 17, z: 97.5 }], [{ x: 31.2, z: 97.1 }], { x: 9.9, z: 92.1 });
	const [told] = run(75, west);
	expect(told.up).toBeLessThan(25);
	expect(told.by).toBeLessThan(60);
});

it('leaves nobody by a horse whose right side is in a wall', async () => {
	let [at, yaw, shut] = [HIDDEN[0], 0, 0];
	for (let x = 13; x < 18; x += 0.25) for (let z = 118; z < 124; z += 0.25) for (let k = 0; k < 8; k++) {
		const h = on({ x, z });
		footing.collide(h as never, 0.55, h.y);
		if (far(h, { x, z }) > 0.01) continue;
		const turn = (k * Math.PI) / 4;
		const side = { x: x + Math.cos(turn) * 0.75, y: h.y, z: z - Math.sin(turn) * 0.75 };
		const was = { ...side };
		footing.collide(side as never, GIRTH, side.y);
		if (far(side, was) > shut) [at, yaw, shut] = [{ x, z }, turn, far(side, was)];
	}
	const { run } = await called([{ x: at.x - 2, z: at.z - 2 }], [at], MINE, yaw);
	const [told] = run(60, west);
	expect(told.up).toBeLessThan(25);
});

/** Keeps the player's eyes on someone from a step away, wherever they go. */
const watching = (game: Game, foe: { at: Vector3 }) => () => {
	const head = foe.at.clone().setY(foe.at.y + 1.6);
	const eyes = Array.from({ length: 16 }, (_, k) => head.clone().add(new Vector3(Math.sin(k), 0, Math.cos(k)))).find((p) => !footing.struck(p, head, true))!;
	game.stage.camera.position.copy(eyes);
	return facing(eyes, foe.at);
};

it('has one who is looked at all the time come along on foot, and go again only when the player goes on', async () => {
	const { allies, game, horse, run, told } = await called([HIDDEN[0]], [HORSES[0]], OPEN, AWAY);
	const [{ foe }] = allies;
	const looks = watching(game, foe);
	run(90, looks);
	expect(told[0]).toMatchObject({ up: Infinity, sent: 1 });
	expect(far(foe.at, game.feet)).toBeLessThan(6);
	game.me.yaw = ahead();
	game.keys.add('KeyW');
	run(20, ahead);
	game.keys.clear();
	run(60, ahead);
	expect(told[0].sent).toBeGreaterThan(1);
	expect(told[0].by).toBeLessThan(Infinity);
});

it('has one whose horse was never near enough to be drawn sit on it from the first', async () => {
	const { allies, game, horse, run } = await called([HIDDEN[0]], [HORSES[0]], { x: -100, z: 132.9 });
	expect(far(horse(1), game.feet)).toBeGreaterThan(115);
	const [told] = run(40, west);
	expect(told.up).toBeLessThan(20);
	expect(told.off).toBeLessThan(0.6);
	const [, x, , z, , rides] = goes(allies.map(({ e }) => e), game.hounds);
	expect(rides).toBe(1);
	expect(far({ x, z }, allies[0].foe.seat!.hips)).toBeLessThan(0.6);
});

/** A place of the player's eyes within 25 m of `at` from where `shows` is seen, by where they are, and nothing of `hidden`. */
function peeks(at: Vector3, shows: (eye: Vector3) => Vector3[], hidden: Vector3[]): Vector3 | undefined {
	for (let r = 3; r < 25; r += 1)
		for (let k = 0; k < 360; k++) {
			const [x, z] = [at.x + Math.sin(k / 57.3) * r, at.z + Math.cos(k / 57.3) * r];
			const stood = on({ x, z });
			footing.collide(stood as never, GIRTH, stood.y);
			unhoused(stood, GIRTH);
			if (far(stood, { x, z }) > 0.01) continue;
			const eye = new Vector3(x, stood.y + 1.6, z);
			if (hidden.every((p) => footing.struck(eye, p, true)) && shows(eye).some((p) => !footing.struck(eye, p, true))) return eye;
		}
}

/** Outside the inn by a corner of it, with their horse beyond it. */
const CORNER = [{ x: -15.62, z: 87.49 }, { x: 13.7, z: 93.6 }];

it.each([
	['shoulder', ...CORNER],
	['horse', HIDDEN[0], HORSES[0]],
])('has one stay on their feet while no more than a %s shows round a corner', async (what, own, theirs) => {
	const { allies, game, horse, run, told } = await called([own], [theirs], MINE);
	const [{ e, foe }] = allies;
	run(6, west);
	const at = foe.at.clone();
	if (what === 'shoulder') expect(HAMLET.some((_, i) => inside(i, at)), 'they stand in a house').toBe(false);
	const h = horse(1);
	const stands = [1.7, 0.9, 0.2].map((up) => at.clone().setY(at.y + up));
	const low = on(h).y;
	const head = new Vector3(h.x + Math.sin(h.yaw) * 1.3, low + 1.55, h.z + Math.cos(h.yaw) * 1.3);
	const rest = [new Vector3(h.x, low + 1, h.z), new Vector3(h.x, low + 2.35, h.z), new Vector3(h.x - Math.sin(h.yaw) * 1.05, low + 1.1, h.z - Math.cos(h.yaw) * 1.05)];
	const shoulders = (eye: Vector3) => {
		const across = eye.clone().sub(at).setY(0).normalize().multiplyScalar(0.35);
		return [1, -1].map((k) => new Vector3(at.x - across.z * k, at.y + 1.35, at.z + across.x * k));
	};
	const eye = what === 'horse' ? peeks(head, () => [head], [...rest, ...stands]) : peeks(at, shoulders, [...stands, ...rest, head]);
	expect(eye, 'there is no such place').toBeTruthy();
	const looks = () => {
		game.stage.camera.position.copy(eye!);
		return facing(eye!, what === 'horse' ? h : at);
	};
	run(7, looks);
	expect(foe.seat).toBe(null);
	expect(game.astride.has(e)).toBe(true);
	run(6, looks);
	expect(game.astride.has(e)).toBe(false);
	expect(told[0].up).toBe(Infinity);
});

it('has one stay on their feet whom the player sees through an open door', async () => {
	const { GLTFLoader } = await vi.importActual<typeof import('three/addons/loaders/GLTFLoader.js')>('three/addons/loaders/GLTFLoader.js');
	const loader = new GLTFLoader().setMeshoptDecoder(MeshoptDecoder);
	loader.register((parser) => Object.assign(parser, { loadTextureImage: async () => new Texture() }) && { name: 'no pictures' });
	const leaf = DOORS.find((l) => HAMLET[l.at].house === 'peasant_house_medium_a')!;
	const { scene } = await loader.parseAsync(Uint8Array.from(readFileSync(new URL('../../public/models/houses/peasant_house_medium_a.glb', import.meta.url))).buffer, '');
	scene.updateMatrixWorld(true);
	const walls: Mesh[] = [];
	scene.traverse((o) => void (o instanceof Mesh && !((o.material as MeshStandardMaterial).alphaTest > 0) && walls.push(o)));
	raised(leaf.at, take(walls));
	for (let n = 0; n < 400; n++) build(5);
	const from = (out: number) => ({ x: leaf.way.x + leaf.nx * out, z: leaf.way.z + leaf.nz * out });
	const { allies, game, run, told } = await called([from(-1.5)], [from(-30)], from(8));
	const [{ foe }] = allies;
	const eye = new Vector3(from(1.5).x, leaf.y + 1.6, from(1.5).z);
	run(6, west);
	const breast = foe.at.clone().setY(foe.at.y + 1.35);
	expect(struck(eye, breast), 'the player does not see them').toBe(null);
	expect(footing.struck(eye, breast)).not.toBe(null);
	run(14, () => {
		game.stage.camera.position.copy(eye);
		return facing(eye, foe.at);
	});
	expect(told[0].up).toBe(Infinity);
	expect(game.astride.size).toBe(0);
});

it('has them come up with a player who gallops off', async () => {
	const { allies, game, horse, run, told } = await called(HIDDEN, HORSES, OPEN, AWAY);
	run(2, ahead);
	game.me.yaw = ahead();
	['KeyW', 'ShiftLeft'].forEach((k) => game.keys.add(k));
	let most = 0;
	run(50, () => {
		most = Math.max(most, ...allies.map(({ foe }) => (foe.seat ? far(foe.at, game.feet) : 0)));
		return ahead();
	});
	game.keys.clear();
	run(40, ahead);
	expect(far(horse(0), OPEN)).toBeGreaterThan(80);
	for (const { foe } of allies) expect(far(foe.at, game.feet)).toBeLessThan(8);
	expect(most, 'none is beyond what is drawn').toBeGreaterThan(115);
	for (const { off } of told) expect(off).toBeLessThan(0.6);
});

it('has those whose horse dies on the way come along on foot', async () => {
	const { allies, game, horse, run, told } = await called(HIDDEN, HORSES, MINE);
	run(6, west);
	expect(allies.every(({ e }) => game.astride.has(e))).toBe(true);
	horse(1).down = horse(2).down = 0;
	run(DT, west);
	expect(game.astride.size).toBe(0);
	run(40, west);
	expect(told.map(({ up }) => up)).toEqual([Infinity, Infinity]);
	for (const { foe } of allies) expect(far(foe.at, game.feet)).toBeLessThan(6);
});

it('has nobody who fights be put on a horse', async () => {
	const { game, run, told } = await called(HIDDEN, HORSES, MINE);
	run(7, west);
	Object.defineProperty(game.fray as NonNullable<Game['fray']>, 'calm', { get: () => false });
	run(20, west);
	expect(game.astride.size).toBe(0);
	expect(told.map(({ up }) => up)).toEqual([Infinity, Infinity]);
});

it('has one who can walk to their horse get there on foot, and others told that they ride where it is', async () => {
	const mine = { x: -16.9, z: 155.7 };
	const { allies, game, horse, run } = await called([{ x: -8, z: 155.7 }], [{ x: -20, z: 160 }], mine);
	const [told] = run(12);
	expect(told.up).toBeLessThan(9);
	expect(told.leapt).toBeLessThan(0.5);
	const [, x, , z, , rides] = goes(allies.map(({ e }) => e), game.hounds);
	expect(rides).toBe(1);
	expect(far({ x, z }, allies[0].foe.seat!.hips)).toBeLessThan(0.6);
});

/** As the plays had them: the player, two companions and the horse of each. */
it.each([
	['at a corner whose way begins opposite to that of its side', { x: -9.31, z: 100.87, yaw: 3.66 }, { x: -13.81, z: 104.05 }, { x: -13.64, z: 102.56, yaw: 4.596 }, { x: -12.33, z: 99.8 }, { x: -17.23, z: 93.82, yaw: 0.637 }],
	['just short of the end of a leg', { x: 91.51, z: 123.11, yaw: 1.18 }, { x: 88.06, z: 121.62 }, { x: 89.51, z: 121.22, yaw: 3.41 }, { x: 93.05, z: 124 }, { x: 87.59, z: 124.62, yaw: 2.883 }],
])('has one who goes round their horse get up on it, who stands %s', async (_, mine, other, others, own, theirs) => {
	const { allies, game, run } = await called([other, own], [others, theirs], mine);
	// Looked at all the while, or they would be put up on it.
	const told = run(14, watching(game, allies[1].foe))[1];
	expect(told.sent).toBe(1);
	expect(told.up).toBeLessThan(8);
	expect(told.leapt).toBeLessThan(0.5);
	expect(told.off).toBeLessThan(0.6);
});

it('has one take the free horse that is nearest', async () => {
	const { run, horse, allies } = await called([{ x: -8, z: 155.7 }], [{ x: -4, z: 168 }, { x: -12, z: 160 }], { x: -5, z: 152 });
	run(12);
	expect(allies[0].foe.seat).toBeTruthy();
	expect(far(allies[0].foe.at, horse(2))).toBeLessThan(0.6);
});

it('has one who gave up go for a horse that comes to hand, though the player stays', async () => {
	const { allies, game, horse, run } = await called([HIDDEN[0]], [HORSES[0]], MINE);
	const [{ e, foe }] = allies;
	const looks = watching(game, foe);
	run(40, looks);
	expect(game.astride.has(e)).toBe(false);
	Object.assign(horse(1), { sent: { x: foe.at.x + 3, z: foe.at.z } });
	run(3, looks);
	expect(game.astride.has(e)).toBe(true);
});

/** One in the open who gets no nearer to any horse until they are let `go`, looked at all the while, with their horses so far off to one side of them each, in metres. */
async function kept(...offs: number[]) {
	const own = { x: OPEN.x + Math.sin(AWAY) * 8, z: OPEN.z + Math.cos(AWAY) * 8 };
	const it = await called([own], offs.map((off) => ({ x: own.x + off, z: own.z })), OPEN, AWAY);
	const [{ foe }] = it.allies;
	const walk = foe.walk;
	foe.walk = () => {};
	// None strolls nearer or further off.
	for (const h of it.game.herd) h.until = Infinity;
	return { ...it, foe, looks: watching(it.game, foe), go: () => void (foe.walk = walk) };
}

it.each([
	[4, false],
	[4, true],
	[12, false],
])('has one who gave up on the nearest horse get up on the next, %s m off, though the player stays, busy: %s', async (off, busy) => {
	const { allies: [{ e }], foe, game, go, horse, looks, run, told } = await kept(2, -off);
	run(8, looks);
	const does = vi.spyOn(game.fray!, 'busy').mockReturnValue(busy);
	run(9, looks);
	expect(game.fray!.called.has(e)).toBe(busy);
	does.mockReturnValue(false);
	run(0.5, looks);
	expect(told[0]).toMatchObject({ up: Infinity, sent: 2 });
	go();
	run(20, looks);
	expect(told[0].up).toBeLessThan(Infinity);
	expect(foe.seat?.horse?.position.distanceTo(new Vector3(horse(2).x, foe.seat.horse.position.y, horse(2).z))).toBeLessThan(0.6);
});

it('has one who gave up on a horse come along on foot rather than set off for one far away, while the player stays', async () => {
	const { game, looks, run, told } = await kept(2, -20);
	run(40, looks);
	expect([told[0].sent, game.astride.size]).toEqual([1, 0]);
});

it('has one who gave up on both horses try neither until the player goes on', async () => {
	const { game, looks, run, told } = await kept(2, -4);
	run(80, looks);
	expect(told[0].sent).toBe(2);
	game.me.yaw = ahead();
	game.keys.add('KeyW');
	run(20, looks);
	expect(told[0].sent).toBeGreaterThan(2);
});

it('has one who gave up on a horse just at hand not try it again while the player stays', async () => {
	const { foe, horse, looks, run, told } = await kept(5);
	run(12, looks);
	expect(far(foe.at, horse(1))).toBe(5);
	run(30, looks);
	expect(told[0].sent).toBe(1);
});

it('has one who gave up on a horse not try it again while the player stays, though they stand now nearer to it, now further off', async () => {
	const { foe, game, horse, looks, run, told } = await kept(5.2);
	const stands = (off: number, seconds: number) => {
		horse(1).until = Infinity;
		foe.at.x = horse(1).x - off;
		run(seconds, looks);
	};
	stands(5.2, 4);
	stands(4.9, 1);
	stands(5.1, 12);
	expect([told[0].sent, game.astride.size]).toEqual([1, 0]);
	stands(4.9, 20);
	expect(told[0].sent).toBe(1);
});

it.each([
	['stays there', false],
	['comes back', true],
])('has one try the first horse again when the player goes on while they try the second, and %s', async (_, back) => {
	const { game, horse, looks, run, told } = await kept(2, -4);
	run(16, looks);
	expect(told[0].sent).toBe(2);
	horse(1).until = Infinity;
	const { x, z } = game.feet;
	let most = 0;
	const rides = (seconds: number, ...keys: string[]) => {
		keys.forEach((k) => game.keys.add(k));
		run(seconds, () => {
			most = Math.max(most, far(game.feet, { x, z }));
			return looks();
		});
		game.keys.clear();
	};
	game.me.yaw = ahead();
	rides(3, 'KeyW', 'ShiftLeft');
	if (back) {
		rides(2, 'KeyW', 'KeyD');
		rides(4, 'KeyW');
	}
	expect(told[0].sent).toBe(2);
	expect(most).toBeGreaterThan(15);
	if (back) expect(far(game.feet, { x, z })).toBeLessThan(14);
	run(35, looks);
	expect(told[0].sent).toBe(3);
});
