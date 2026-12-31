import { Object3D, PerspectiveCamera, Scene, Vector3 } from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Arm, GRIPPING } from '../arms';
import type { Trade } from '../craft';
import type { Game } from '../game';
import { GEMS } from '../jewelry';
import { Hands } from '../moves';
import { Pack, type Ref } from '../pack';
import { rig } from '../rig.fixture';
import { Skills, action, needs } from '../skill';
import { HANDLE, SLANT } from '../sword';
import { BOARDS } from '../tannery';
import { HAMLET, ground, road, woods } from '../valley';
import { EYE } from '../walker';
import { POSTS } from '../grindery';
import { CLOSES, Plaiting, Setting } from '../jewels';
import { jeweller } from './jeweller';

const DT = 1 / 60;
const { body } = await rig('character');

const post = GEMS;

function at() {
	const own = body();
	const hands = new Hands(new Arm(own, 'l'), new Arm(own, 'r', GRIPPING));
	hands.right.hold(new Object3D(), HANDLE, SLANT);
	const camera = new PerspectiveCamera();
	const pack = new Pack();
	const trades: Trade[] = [];
	const y = ground(post);
	// Before the post, on the side its +z looks to, with x to the right of whoever stands there.
	const on = (x: number, z: number, up = 0) => new Vector3(post.x + Math.cos(post.yaw) * x + Math.sin(post.yaw) * z, y + up, post.z - Math.sin(post.yaw) * x + Math.cos(post.yaw) * z);
	const feet = on(0, 0.85);
	const game = {
		trades, pack, hands, own, later: [], jolt: new Vector3(), skills: new Skills({ smithing: needs('smithing', 20), leatherworking: needs('leatherworking', 20) }), shield: { sheathed: true }, stage: { camera, spread: 1 }, feet, me: { yaw: 0, pitch: 0 }, legs: {},
		leans: 0, sink: 0, awake: true, menu: null, life: { dead: null }, rides: false, carries: null, swapping: false, blocking: false,
	} as unknown as Game;
	const run = jeweller(game, new Scene());
	const [mine] = trades;
	/** Where on the work the player looks, in metres from its middle: to the right, and away. */
	const looks = { x: 0, y: 0 };
	let now = 0;
	const step = (seconds = DT) => {
		for (let t = 0; t < seconds - 1e-6; t += DT) {
			camera.position.copy(on(0, 0.85 - game.leans, EYE - game.sink));
			camera.lookAt(on(looks.x, -looks.y, post.high));
			camera.updateMatrixWorld(true);
			run(DT, (now += DT));
			hands.update(DT, 0, false);
		}
	};
	const choose = (what: string) => {
		mine.asks = true;
		step();
		mine.answers = Number(mine.talk!.choices.find(([, says]) => says.startsWith(what))![0]);
		step();
		step(0.8);
	};
	return { mine, pack, game, looks, step, choose };
}

describe("the jeweler's bench", () => {
	it('stands on level ground, clear of all that is near it', () => {
		for (const [x, z] of [[-0.4, -0.4], [0.4, 0.4], [1, 0]]) expect(Math.abs(ground({ x: post.x + x, z: post.z + z }) - ground(post))).toBeLessThan(0.12);
		for (const { walls } of HAMLET) for (const w of walls) expect(Math.abs(post.x - w.x) > w.w / 2 + 0.6 || Math.abs(post.z - w.z) > w.d / 2 + 0.6).toBe(true);
		for (const b of [...BOARDS, ...POSTS]) expect(Math.hypot(b.x - post.x, b.z - post.z)).toBeGreaterThan(1.6);
		expect(Math.abs(post.x - road(post.z))).toBeGreaterThan(1.5);
		expect(woods().every((t) => Math.hypot(t.x - post.x, t.z - post.z) > 1.6)).toBe(true);
	});

	const give = (pack: Pack, all: [Ref, number][]) => all.forEach(([ref, n]) => pack.add(ref, n));

	/** Goes at a piece with what is known of it, since every roll comes out alike. */
	const works = (what: string, all: [Ref, number][], makes: Ref, hits: (now: number) => { x: number; y: number } | null) => {
		const { mine, pack, looks, step, choose } = at();
		give(pack, all);
		choose(what);
		expect(mine.out).toBe(true);
		for (let n = 0; mine.gauge && n < 4000; n++) {
			const to = hits(n);
			if (to) {
				Object.assign(looks, to);
				// The eye is there a frame before the hand.
				step();
				mine.strikes = true;
			}
			step(to ? 0.25 : DT);
		}
		step(1.5);
		expect([mine.out, pack.count(makes), ...all.map(([ref]) => pack.count(ref))]).toEqual([false, 1, ...all.map(() => 0)]);
	};
	const same = 0.2;
	beforeEach(() => void vi.spyOn(Math, 'random').mockReturnValue(same));
	afterEach(() => void vi.restoreAllMocks());

	it('has a stone set by whoever presses the claw it leans to', () => {
		const w = new Setting(action('smithing', 'set-sapphire-ring'), 20, () => same);
		works('Sapphire Ring', [['sapphire', 1], ['coin', 40]], 'sapphire-ring', () => {
			const { x, y } = w.lean;
			const by = (k: number) => w.way(k).x * x + w.way(k).y * y;
			const [k] = w.shut.map((_, k) => k).filter((k) => w.shut[k] < CLOSES).sort((a, b) => by(b) - by(a) || w.shut[a] - w.shut[b]);
			expect(w.press(k)).toBe('closes');
			return { x: w.way(k).x * 0.05, y: w.way(k).y * 0.05 };
		});
	});

	it('has a cord plaited by whoever goes by the beads', () => {
		const w = new Plaiting(action('leatherworking', 'plait-wolf-tooth-necklace'), 20, () => same);
		works('Wolf-Tooth Necklace', [['wolf-fang', 5], ['leather', 1]], 'wolf-tooth-necklace', () => {
			const left = w.strands[0] === w.wants[w.laid];
			w.cross(left);
			return { x: left ? -0.05 : 0.05, y: 0 };
		});
	});

	it('leaves a band as it was for whoever comes back to it, and takes nothing for it', () => {
		const { mine, pack, step, choose } = at();
		give(pack, [['iron-bar', 1], ['bronze-bar', 1]]);
		choose('Iron Band');
		mine.asks = true;
		step(2);
		expect([mine.out, pack.count('iron-bar'), pack.count('iron-band')]).toEqual([false, 1, 0]);
		choose('Iron Band');
		expect(mine.gauge).not.toBeNull();
	});
});
