import { BoxGeometry, Group, Matrix4, Mesh, Quaternion, Vector3, type Scene, type ShaderMaterial } from 'three';
import type { Glow } from '../brands';
import { WORKS, place, post } from '../folk';
import { BAR, BED, BELLOWS, TONGS, embers, lid, rib, stand, tongs } from '../forge';
import { flame, fire } from '../fire';
import { Enemy, Folk, type Game, type System } from '../game';
import { HAMMER, INKED, hammer, inkAt, inks, part } from '../gear';
import { surface } from '../psx';
import { casts } from '../shadow';
import { Shards } from '../shards';
import { plume, smoke } from '../smoke';
import { HAMLET, floor } from '../valley';

/** How near the player any of it goes on, and how near its fire lights them, in metres. */
const SEEN = 70;
const LIGHTS = 24;
/** How hot the fire is kept while the smith is about, and how much hotter a push of the bellows has it, for how long, in seconds. */
const KEPT = 0.4;
const BLOWN = { much: 0.55, fades: 1.1 };
/** From when to when the smith has it burn, in hours. */
const DAY = [7, 19.5] as const;
/** How long the bellows take to be pushed shut and to open again, in seconds. */
const PUSH = { down: 0.28, up: 0.75 };
/** The smith's blow: how long each is, how much of that the hammer rises, stays up and falls, how many follow one another, and for how many blows' time the smith then rests. */
const BLOW = { long: 0.92, rises: 0.5, stays: 0.6, falls: 0.7, many: 6, rests: 3 };
/** How far over the anvil and back from it the fist is with the hammer up, and as it lands, in metres. */
const UP = { over: 0.62, back: 0.46 };
const DOWN = { over: 0.07, back: HAMMER.head - HAMMER.held };
/** How far over the anvil the middle of the hammer's head is as it lands, in metres. */
const FACE = 0.08;
/** How long the iron on the anvil is, and which way from there the tongs go to the smith's left hand: to the side, back and up. */
const ROD = 0.3;
const HOLDS = { left: 0.75, back: 0.65, up: 0.12 };
/** How far from the wrist the fist closes, in metres. */
const PALM = 0.08;
/** How often the smith pushes the bellows, in seconds. */
const PUMPS = 1.9;

const smooth = (t: number) => t * t * (3 - 2 * t);
/** How high the smith's hammer is, 0 to 1, so far into a blow, 0 to 1. */
export function lifted(t: number): number {
	const { falls, rises, stays } = BLOW;
	if (t < rises) return smooth(t / rises);
	if (t < stays) return 1;
	return t < falls ? 1 - ((t - stays) / (falls - stays)) ** 2 : 0;
}

/** The fire in the smithy's forge, its bellows, and the smith at work there, once its walls are `up`. */
export function forge(game: Game, scene: Scene, up: (at: number) => boolean): System {
	const { feet } = game;
	const { house, anvil, bellows, hearth } = WORKS;
	const { yaw } = HAMLET[house];
	const base = floor(house);
	const at = (u: number, y: number, v: number) => {
		const p = place(house, u, v);
		return new Vector3(p.x, base + y, p.z);
	};
	const sheet = inks();
	const plain = surface({ map: sheet, smooth: true });
	const hot = surface({ map: sheet, smooth: true, glow: 0.9 });

	const coals = new Mesh(embers(), hot);
	const cold = new Mesh(embers(true), plain);
	coals.position.copy(at(hearth.u, hearth.y - BED.down, hearth.v));
	cold.position.copy(coals.position);
	const [blaze, smokes] = [new Mesh(flame(), fire()), new Mesh(plume(), smoke())];
	blaze.position.copy(coals.position).y -= 0.05;
	smokes.position.copy(coals.position).y += 0.5;
	for (const o of [blaze, smokes]) o.frustumCulled = false;

	const works = new Group();
	works.position.copy(at(bellows.u, WORKS.ground + BELLOWS.high, bellows.v));
	works.rotation.y = yaw;
	const board = new Mesh(lid(), plain);
	const folds = Array.from({ length: BELLOWS.ribs }, () => new Mesh(rib(), plain));
	works.add(casts(new Mesh(stand(), plain)), board, ...folds);

	const top = at(anvil.u, anvil.y, anvil.v);
	const tool = casts(new Mesh(hammer(), plain));
	const iron = surface({ map: sheet, smooth: true, glow: 1 });
	const rod = new Mesh(part(new BoxGeometry(0.04, 0.025, ROD), 'vitality'), iron);
	rod.position.copy(top).y += 0.015;
	const nips = casts(new Mesh(tongs(), plain));
	const sparks = new Shards(sheet, INKED);
	sparks.floor = base + WORKS.ground;
	const all = [coals, cold, blaze, smokes, works, tool, rod, nips];
	scene.add(...all, sparks.mesh);
	game.later.push(...all, sparks.mesh);
	works.updateMatrixWorld(true);

	const glow: Glow = { at: coals.position.clone().setY(coals.position.y + 0.55), lit: 0, yields: true };
	let heat = 0;
	let kick = 0;
	/** How far the bellows are shut, 0 to 1, and whether they are being pushed. */
	let [shut, pushed] = [0, false];
	let blown = 0;
	let [struck, pumped] = [0, 0];
	const [fist, haft, wrist, to, grip] = [new Vector3(), new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	const [side, turn] = [new Vector3(), new Matrix4()];
	const upright = new Vector3(0, 1, 0);
	/** Where the smith's hammer lies when nobody has it. */
	const laid = { at: at(anvil.u - 0.17, anvil.y + 0.03, anvil.v - 0.02), turn: new Quaternion().setFromAxisAngle(new Vector3(1, 0, 0), Math.PI / 2) };

	const blow = () => {
		[pushed, kick] = [true, 1];
		if (Math.hypot(feet.x - coals.position.x, feet.z - coals.position.z) < LIGHTS) sparks.burst(coals.position, upright, 3, inkAt('gold'), 0.22);
	};

	/** Who works here now, and at what; nobody who is spoken to, or is on their way. */
	function smith(): { e: number; at: 'anvil' | 'bellows' } | null {
		const e = Folk.findIndex((f) => f?.who.row === 'smith');
		const [v, foe] = [Folk[e], Enemy[e]];
		if (!v || !foe || foe.fallen || v.walk || v.fear || v.hurt || !v.to.works) return null;
		if (Math.hypot(foe.at.x - v.to.x, foe.at.z - v.to.z) > 0.5 || Math.cos(foe.figure.rotation.y - v.to.yaw) < 0.9) return null;
		return { e, at: v.to.works };
	}

	return (dt, now) => {
		const near = up(house) ? Math.hypot(feet.x - top.x, feet.z - top.z) : Infinity;
		for (const o of all) o.visible = near < SEEN;
		if (near > SEEN) {
			sparks.mesh.visible = false;
			return;
		}
		const hour = ((game.hours % 24) + 24) % 24;
		const kept = hour > DAY[0] && hour < DAY[1] ? KEPT : 0;
		if (game.forge.blown !== blown) {
			blown = game.forge.blown;
			blow();
		}
		kick = Math.max(0, kick - dt / BLOWN.fades);
		heat += (Math.min(1, Math.max(kept, game.forge.heat) + (kept || game.forge.heat ? BLOWN.much * kick : 0)) - heat) * (1 - Math.exp(-dt * 5));

		const busy = smith();
		const swings = busy?.at === 'anvil' && !game.smith.out;
		if (busy?.at === 'bellows') {
			pumped += dt;
			if (pumped > PUMPS) {
				pumped = 0;
				blow();
			}
		}
		if (pushed) {
			shut = Math.min(1, shut + dt / PUSH.down);
			if (shut === 1) pushed = false;
		} else shut = Math.max(0, shut - dt / PUSH.up);
		const lies = BELLOWS.open + (BELLOWS.shut - BELLOWS.open) * smooth(shut);
		board.rotation.z = -lies;
		folds.forEach((f, k) => (f.rotation.z = (-lies * (k + 1)) / (folds.length + 1)));

		const wavers = 0.94 + 0.04 * Math.sin(now * 5.1) + 0.02 * Math.sin(now * 12.7);
		(hot.uniforms as ShaderMaterial['uniforms']).uGlow.value = (0.6 + 0.5 * heat) * wavers;
		coals.visible = heat > 0.08;
		cold.visible = !coals.visible;
		blaze.visible = heat > 0.08;
		blaze.scale.setScalar(0.55 + 0.75 * heat);
		smokes.visible = heat > 0.15;
		smokes.scale.setScalar(1.5);
		(smokes.material as ShaderMaterial).uniforms.uMuch.value = 0.5 + 0.3 * heat;
		glow.lit = heat > 0.02 && near < LIGHTS ? Math.min(1, 0.25 + heat * 0.8) * wavers : 0;
		if (glow.lit) game.fires.push(glow);

		rod.visible = nips.visible = swings;
		tool.visible = !game.smith.out;
		if (busy) {
			const foe = Enemy[busy.e];
			foe.figure.getObjectByName('hand_r')!.getWorldPosition(wrist);
			if (swings) {
				const was = struck;
				struck = (struck + dt / BLOW.long) % (BLOW.many + BLOW.rests);
				const on = struck < BLOW.many;
				const high = on ? lifted(struck % 1) : 0.25;
				if (on && was % 1 < BLOW.falls && struck % 1 >= BLOW.falls && near < LIGHTS) sparks.burst(top, upright, 7, inkAt('gold'), 0.26);
				to.set(foe.at.x - top.x, 0, foe.at.z - top.z).normalize();
				fist.copy(top).addScaledVector(to, DOWN.back + (UP.back - DOWN.back) * high).setY(top.y + 0.03 + DOWN.over + (UP.over - DOWN.over) * high);
				// The iron is held from the smith's left.
				grip.set(to.z, 0, -to.x).multiplyScalar(-HOLDS.left).addScaledVector(to, HOLDS.back).normalize();
				rod.rotation.y = Math.atan2(grip.x, grip.z);
				haft.copy(grip).multiplyScalar(Math.cos(HOLDS.up)).setY(Math.sin(HOLDS.up));
				grip.multiplyScalar(ROD / 2 - 0.03).add(rod.position).addScaledVector(haft, TONGS);
				nips.position.copy(grip);
				nips.quaternion.setFromUnitVectors(upright, haft.negate());
				foe.reins(grip.addScaledVector(to, PALM).clone(), fist.clone().addScaledVector(to, PALM));
				tool.position.copy(wrist).addScaledVector(to, -PALM);
				// Its head is on the metal as it lands, and over the smith's shoulder when it is up.
				haft.copy(to).multiplyScalar(-Math.cos(high * 1.9)).setY(Math.sin(high * 1.9));
				fist.copy(rod.position).setY(top.y + FACE).sub(tool.position).normalize();
				haft.lerp(fist, Math.max(0, 1 - high * 3)).normalize();
				tool.position.addScaledVector(haft, -HAMMER.held);
				// The face of it goes down first.
				side.crossVectors(upright, to).normalize();
				tool.quaternion.setFromRotationMatrix(turn.makeBasis(side, haft, fist.crossVectors(side, haft)));
				return void sparks.update(dt, game.stage.camera.position);
			}
			if (busy.at === 'bellows') foe.reins(null, board.localToWorld(to.set(BAR.x, BAR.y, 0)));
		}
		tool.position.copy(laid.at);
		tool.quaternion.copy(laid.turn);
		sparks.update(dt, game.stage.camera.position);
	};
}
