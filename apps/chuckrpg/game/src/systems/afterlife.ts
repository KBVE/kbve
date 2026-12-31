import type { Vector3 } from 'three';
import { Beast } from '../beast';
import { Enemy, Side, Struck, bodies, targets, type Game, type System } from '../game';
import { PRICE, greet, paid } from '../keeper';
import { Place } from '../place';
import { Portal, beside } from '../portal';
import { SPELL, TORCH, scene as shared } from '../psx';
import { DOOR, FOG, KEEPER, LAMP, Realm, footing } from '../realm';
import { held, saves } from '../roster';
import { COMPANY, lamented, raise } from './foes';
import { words } from '../words';

/** How far from the way there the player can be before it closes, in metres. */
const LEAVES = 11;
/** How near the keeper someone must be to speak with him, how far off they have left, in metres, and how near the middle of the view he must be, as a cosine. */
const SPEAKS = 2.6;
const PARTS = 3.6;
const FACED = 0.7;
/** How far before the way back those who were brought back wait, less the 1.3 that raise() has them stand off, in metres. */
const WAITS = 0.5;

/** The way to the soul realm that a prayer opens, and all that happens there. `pass` goes before all else, and takes the player through. */
export function afterlife(game: Game): { run: System; pass: (dt: number) => void; place: Place } {
	const { feet, me, pack, realm, stage, torch } = game;
	const { camera, world } = stage;
	const souls = new Realm(game.figures, game.stuff, COMPANY.length);
	const place = new Place(souls.scene, stage.renderer);
	const way = new Portal();
	world.add(way.mesh);
	game.later.push(way.mesh);
	souls.door.call(DOOR, KEEPER);
	souls.door.wanted = false;
	place.use();
	shared.uFog.value.setRGB(...FOG.colour);
	shared.uAmbient.value.setRGB(...FOG.ambient);
	shared.uFogRange.value.set(...FOG.range);
	stage.home.use();
	/** Whether the player comes back with someone, which is kept once they stand there. */
	let owed = false;
	/** Where the eye and the feet were a frame ago. */
	let last = { x: 0, z: 0 };
	let was = { x: 0, z: 0 };

	function enter(): void {
		realm.in = true;
		game.altar.talk = null;
		// They are in view from there, whether or not they were from here.
		for (const e of bodies(game)) Enemy[e].figure.visible = true;
		for (const e of targets(game)) if (Struck[e] instanceof Beast) Struck[e].figure.visible = true;
		souls.scene.add(...game.self);
		stage.show(place, (p) => way.map(p, souls.door).at);
		feet.level = footing;
		souls.door.wanted = false;
		game.hands.move = null;
		game.blocking = game.hands.holding = false;
		// A kick that was under way is not seen to its end there.
		game.led = game.legs.kick = game.rolls = null;
		game.sink = game.legs.twist = 0;
	}

	function leave(): void {
		realm.in = false;
		realm.talk = null;
		realm.prompts = [];
		world.add(...game.self);
		stage.show(stage.home, (p) => souls.door.map(p, way).at);
		feet.level = game.ground;
		way.wanted = false;
	}

	function pass(dt: number): void {
		const { x, z } = camera.position;
		const by = { x: x - last.x, z: z - last.z };
		last = { x, z };
		const [from, to] = realm.in ? [souls.door, way] : [way, souls.door];
		// Further than that in one frame nobody walks.
		if (!dt || Math.hypot(by.x, by.z) > 0.5 || game.life.dead !== null || !from.takes({ x, z }, by)) return;
		const { at, turn } = from.exit(camera.position, to);
		if (realm.in) leave();
		else enter();
		[feet.x, feet.z] = [at.x, at.z];
		me.yaw += turn;
		last = { x: at.x, z: at.z };
	}

	function talk(): void {
		const off = Math.hypot(feet.x - KEEPER.x, feet.z - KEEPER.z);
		const ahead = (-Math.sin(me.yaw) * (KEEPER.x - feet.x) - Math.cos(me.yaw) * (KEEPER.z - feet.z)) / off;
		const near = off < SPEAKS && ahead > FACED;
		const { asks, answers } = realm;
		[realm.asks, realm.answers] = [false, null];
		const left = lamented(game);
		if (realm.talk) {
			if (asks || off > PARTS) realm.talk = null;
			else if (answers && realm.talk.choices.some(([key]) => key === String(answers)) && pack.pay(PRICE * answers)) {
				// They wait on the other side, where the player can see them.
				raise(game, left.slice(0, answers), way.front(WAITS));
				owed = true;
				souls.free(answers);
				if (held(game)) saves(game);
				realm.talk = paid(answers, left.length - answers);
			}
		} else if (asks && near) {
			realm.talk = greet(left.length, pack.count('coin'));
			// However it goes, there is a way back.
			souls.door.wanted = true;
		}
		realm.prompts = near && !realm.talk ? [['E', words('prompts.speak_keeper')]] : [];
	}

	/** `held` is the torch in the player's hand, where its light falls. */
	function lamps(held: Vector3): void {
		place.lit = [{ torch: { ...LAMP, hangs: true }, far: 0 }];
		for (let i = 0; i <= SPELL; i++) shared.uLampColors.value[i].setScalar(0);
		shared.uLamps.value[0].set(LAMP.x, LAMP.y, LAMP.z, LAMP.reach);
		shared.uLampColors.value[0].set(...LAMP.colour);
		[torch.lit > 0 ? { lit: torch.lit, at: held, tint: TORCH } : null, souls.door.glow].forEach((glow, i) => {
			if (!glow?.lit) return;
			shared.uLamps.value[SPELL - 1 - i].set(glow.at.x, glow.at.y, glow.at.z, i ? 6 : 9);
			shared.uLampColors.value[SPELL - 1 - i].copy(glow.tint).multiplyScalar(glow.lit * 0.9);
		});
	}

	function here(dt: number): void {
		const { calls } = game;
		game.calls = null;
		if (calls) {
			const at = beside(feet, calls, game.ground);
			if (at) {
				way.call(at, feet);
				pack.news.push(words('news.realm_opens'));
			}
		}
		if (way.wanted && way.far(feet) > LEAVES) way.wanted = false;
		way.update(dt);
		if (way.glow.lit) game.fires.push(way.glow);
		if (owed) {
			owed = false;
			pack.news.push(words('news.dead_return'), saves(game));
		}
		stage.through = way.open ? { from: way, to: souls.door, place } : null;
		if (!way.open) return;
		const eye = way.map(camera.position, souls.door).at;
		souls.gather(lamented(game).length);
		// It sheds its light there too, and is gone once the player is through.
		[souls.door.open, souls.door.wanted] = [way.open, false];
		souls.update(dt, eye, eye, 0);
		place.use();
		lamps(way.map(torch.at, souls.door).at);
		stage.home.use();
	}

	function there(dt: number): void {
		const pace = Math.min(1, Math.hypot(feet.x - was.x, feet.z - was.z) / Math.max(dt, 1e-3) / 3);
		was = { x: feet.x, z: feet.z };
		talk();
		souls.update(dt, camera.position, feet, pace);
		lamps(torch.at);
		game.lit = place.lit;
		for (const e of bodies(game)) if (Side[e] === 'ally' && !Enemy[e].fallen) Enemy[e].update(dt, camera.position);
		stage.through = souls.door.open ? { from: souls.door, to: way, place: stage.home } : null;
	}

	return { run: (dt) => (realm.in ? there(dt) : here(dt)), pass, place };
}
