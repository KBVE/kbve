import { Vector3, type Scene } from 'three';
import { heavens } from '../day';
import { nearest, type Bed } from '../flowers';
import type { Game, System } from '../game';
import { fly, hatch, type Flight } from '../insect';
import { settles } from '../resting';
import { footing } from '../valley';
import { View, toured } from '../view';
import { housed, keep } from './insects';
import { Puppet, animal, type Model } from './puppet';

/** How many there are about the player, how near and far from them they come, past what they are taken away once unseen, and past what they are not drawn, in metres. */
const COUNT = 7;
const COMES = [4, 11] as const;
const GOES = 20;
const SEEN = 20;
/** In how many colours they come. */
const COLOURS = 5;
/** How much slower than a bee it does everything, and how far it is thrown up and down by each beat, in metres. */
const SLOW = 0.72;
const BOBS = 0.05;
/** How fast it beats its wings, and opens and shuts them where it sits. */
const BEATS = 2.2;
const BASKS = 0.6;
/** How far from where it meant to set down it looks for a flower, in metres, and how much of the wind takes it along. */
const SEEKS = 1.6;
const BLOWN = 0.4;

const random = Math.random;
const at = new Vector3();
const height = (x: number, z: number) => footing.ground(at.set(x, 0, z), 0, footing.ground(at, 0, -Infinity) + 1.2);

/** Butterflies about the flowers of the valley by day. */
export function butterflies(game: Game, scene: Scene, bed: () => Bed | null = () => null): System {
	const { feet } = game;
	const { camera } = game.stage;
	const view = new View(camera);
	const models: Model[] = [];
	let loading = false;
	const all: { f: Flight; body: Puppet; bobs: number; phase: number }[] = [];
	const [last, look] = [new Vector3(), new Vector3()];
	let first = true;
	let entered = false;
	/** How long it has gone on, without the time the game stood still. */
	let time = 0;
	const flower = (x: number, z: number, most = SEEKS) => {
		const flowers = bed();
		return flowers && nearest(flowers, x, z, most);
	};

	const hidden = (x: number, y: number, z: number) => !view.has(look.set(x, y, z), 0.5) || camera.position.distanceTo(look) > SEEN;

	/** Has one be on a flower near the player that they do not look at. */
	function make(): void {
		const [a, r] = [random() * Math.PI * 2, COMES[0] + (COMES[1] - COMES[0]) * random()];
		const [x, z] = [feet.x + Math.cos(a) * r, feet.z + Math.sin(a) * r];
		const on = flower(x, z);
		if (bed() && !on) return;
		const f = hatch(on?.x ?? x, on?.z ?? z, height, random);
		if (housed(f.x, f.z)) return;
		f.seat = on?.high ?? 0;
		f.y += f.seat;
		if (entered && !hidden(f.x, f.y, f.z)) return;
		const body = new Puppet(models[Math.floor(random() * models.length)], 'sit');
		scene.add(settles(body.root));
		all.push({ f, body, bobs: 0, phase: random() * 9 });
	}

	return (dt) => {
		time += dt;
		entered ||= game.awake;
		if (!models.length) {
			if (!loading) void Promise.all(Array.from({ length: COLOURS }, (_, i) => animal(`butterfly${i + 1}`, new Vector3()))).then((m) => models.push(...m), (e) => console.warn('no butterflies', e));
			loading = true;
			return;
		}
		const day = heavens.uNight.value < 0.3;
		const speed = first ? 0 : Math.hypot(feet.x - last.x, feet.z - last.z) / (dt || 1);
		last.set(feet.x, 0, feet.z);
		first = false;
		view.look(toured(game));
		if (day && all.length < COUNT) make();
		const threat = { x: feet.x, z: feet.z, speed };
		for (let i = all.length - 1; i >= 0; i--) {
			const one = all[i];
			const { f, body } = one;
			if ((!day || Math.hypot(f.x - feet.x, f.z - feet.z) > GOES) && hidden(f.x, f.y, f.z)) {
				body.dispose();
				all.splice(i, 1);
				continue;
			}
			if (dt) fly(f, dt * SLOW, height, random, threat, keep, flower);
			const flies = f.mode !== 'sit';
			if (f.mode === 'fly') {
				f.x += game.wind.way.x * game.wind.strength * BLOWN * dt;
				f.z += game.wind.way.y * game.wind.strength * BLOWN * dt;
				keep(f);
			}
			const { root } = body;
			one.bobs += (+(f.mode === 'fly') - one.bobs) * (1 - Math.exp(-dt * 6));
			root.position.set(f.x, f.y + one.bobs * BOBS * Math.sin(time * 9 + one.phase), f.z);
			root.rotation.set(f.pitch * 0.5, f.yaw, f.bank);
			const away = camera.position.distanceTo(root.position);
			root.visible = away < SEEN && view.has(root.position, 0.5);
			if (root.visible) body.play(flies ? 'fly' : 'sit', dt, flies ? BEATS : BASKS);
		}
	};
}
