import { Vector3 } from 'three';
import type { Game, System } from '../game';
import { blocks } from './crowd';
import { barred } from '../closing';
import { EYE, RADIUS, RUN, WALK } from '../walker';
import { dress } from '../menu';
import { TRAITS, trait } from '../traits';
import { words } from '../words';
import { warding } from './guard';
import { reins } from './reins';
import { drawn, eyes, facing } from '../mount';

/** Walks the player, and moves their eyes, legs and hands with them. */
export function player(game: Game): System {
	const { bearing, feet, hands, keys, legs, me } = game;
	const { camera, near } = game.stage;
	/** How quickly the view turns the way the body does while it climbs. */
	const TURNS = 5;
	const step = new Vector3();
	/** How fast the eyes catch up after a doorway, in metres a second: little beside a walk. */
	const CATCHES = 0.7;
	const held = (...codes: string[]) => (codes.some((c) => keys.has(c)) ? 1 : 0);
	/** How far the knees give on landing, in metres. */
	let dip = 0;
	/** How far a strike has them off the floor, and how much their knees give after it, in metres. */
	let hop = 0;
	const GIVES = 0.045;
	/** How far their eyes are still behind their feet after a stair, in metres; how much of a rise is no slope, and how quickly they catch up. */
	let lags = 0;
	const STAIR = 0.03;
	const EASES = 9;
	const LAGS = 0.6;
	/** How near a ceiling eyes come, in metres. */
	const UNDER = 0.12;
	/** How far they bow under one, in metres, and how quickly they do. */
	let bows = 0;
	const BOWS = 14;
	/** Energy a second of running takes, a jump takes, and that has to come back after running out before they can run again. */
	const RUNS = 8;
	const LEAPS = 6;
	const RESTED = 25;
	let spent = false;
	const hold = reins(game);

	let had = TRAITS.map((t) => trait(game.skills, t));
	let taught = 0;

	/** Tells of a trait that has grown, and makes room for what it lets them hold. */
	const grows = () => {
		taught = game.skills.taught;
		const now = TRAITS.map((t) => trait(game.skills, t));
		if (now.every((n, i) => n === had[i])) return;
		now.forEach((much, i) => much > had[i] && game.pack.news.push(words('news.trait_rose', { trait: words(`traits.${TRAITS[i]}`), much })));
		had = now;
		dress(game);
	};

	return (dt) => {
		if (taught !== game.skills.taught) grows();
		game.energy.update(dt);
		game.mana.update(dt);
		if (game.rides) {
			// The horse carries them: the keys are its reins, and their eyes go where its back does.
			const { eye, lean, climb } = game.rides;
			legs.seat = game.rides;
			[feet.x, feet.z] = [eye.x, eye.z];
			legs.update(dt, 0, 0, false);
			legs.place(feet, me.yaw, me.pitch);
			if (climb) {
				// Climbing on or off, the eyes are their body's, as it goes through the same clip an ally's does.
				camera.position.copy(eyes(legs.figure, camera.position).lerp(eye, drawn(climb.t)));
				const turn = facing(legs.figure) - me.yaw;
				me.yaw += Math.atan2(Math.sin(turn), Math.cos(turn)) * (1 - Math.exp(-dt * TURNS));
			} else camera.position.copy(eye);
			near.visible = !climb;
			game.jolt.multiplyScalar(Math.exp(-dt * 9));
			camera.rotation.set(me.pitch + game.jolt.x, me.yaw + game.jolt.y, game.jolt.z - lean);
			camera.updateMatrixWorld();
			game.stopped -= dt;
			hold(dt, game.rides);
			hands.update(dt, 0, game.blocking, 0);
			bearing.update(camera.quaternion);
			return;
		}
		legs.seat = null;
		near.visible = true;
		hold(dt, null);
		step.set(held('KeyD', 'ArrowRight') - held('KeyA', 'ArrowLeft'), 0, held('KeyS', 'ArrowDown') - held('KeyW', 'ArrowUp'));
		if (game.led) step.set(game.led.x / RUN, 0, game.led.z / RUN).applyAxisAngle(camera.up, -me.yaw);
		if (!game.led || step.length() > 1) step.normalize();
		// Only ahead is run: back and aside stay a walk, as legs go.
		spent = game.energy.now <= 0 || (spent && game.energy.now < RESTED);
		game.runs = !spent && !game.led && !game.blocking && !legs.stoops && !!held('ShiftLeft', 'ShiftRight') && -step.z > 0.5;
		if (!game.led) step.multiplyScalar((game.runs ? 1 : WALK / RUN) * game.pace * (game.blocking ? (warding(game)?.walks ?? 1) : 1));
		const speed = Math.min(1, (step.length() * RUN) / WALK);
		legs.update(dt, step.x * RUN, step.z * RUN, !feet.grounded, feet.rise, feet.landed);
		step.applyAxisAngle(camera.up, me.yaw);
		game.strides.copy(step).multiplyScalar(RUN);
		const [stood, was] = [feet.grounded, { x: feet.x, y: feet.y, z: feet.z }];
		feet.step(dt, step.x, step.z, blocks(game, feet, !step.lengthSq()));
		if (game.outside) barred(was, feet, RADIUS, game.hours, game.ajar);
		if (stood && !feet.grounded && feet.rise > 0) game.energy.spend(LEAPS);
		if (game.runs && feet.grounded && !game.energy.spend(RUNS * dt)) game.runs = false;

		const hopped = hop;
		hop = feet.grounded && !game.rolls ? hands.hop : 0;
		dip = Math.max(dip * Math.exp(-dt * 9), Math.min(0.12, feet.landed * 0.02), hopped && !hop ? GIVES : 0);
		const rose = feet.y - was.y;
		lags *= Math.exp(-dt * EASES);
		if (stood && feet.grounded && Math.abs(rose) > STAIR + Math.hypot(feet.x - was.x, feet.z - was.z)) lags = Math.max(-LAGS, Math.min(LAGS, lags - rose));
		const foot = feet.y + hop + lags;
		const eye = foot + EYE - dip - game.sink;
		bows += (Math.max(0, eye + UNDER - (feet.level.roof?.(feet) ?? Infinity)) - bows) * (1 - Math.exp(-dt * BOWS));
		const leant = game.leansTo ?? me.yaw;
		camera.position.set(feet.x - Math.sin(leant) * game.leans, eye - bows, feet.z - Math.cos(leant) * game.leans);
		game.slip.setLength(Math.max(0, game.slip.length() - CATCHES * dt));
		camera.position.add(game.slip);
		game.jolt.multiplyScalar(Math.exp(-dt * 9));
		camera.rotation.set(me.pitch + game.jolt.x, me.yaw + game.jolt.y, game.jolt.z);
		camera.updateMatrixWorld();
		legs.place({ x: feet.x, y: foot, z: feet.z }, me.yaw, me.pitch);

		game.stopped -= dt;
		hands.update(game.stopped > 0 ? dt * 0.1 : dt, feet.grounded && !game.rolls ? speed : 0, game.blocking, feet.rise);
		bearing.update(camera.quaternion);
	};
}
