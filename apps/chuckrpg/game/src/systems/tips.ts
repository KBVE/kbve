import { Vector3 } from 'three';
import { Enemy, In, Struck, edge, here, type Game, type System } from '../game';
import { SWORD, tippedOf } from '../pack';
import { trunk } from '../smite';
import { BLOW, FIRE, ICE, Motes } from '../sorcery';
import { Drops, Venom, takes, works } from '../spells/venom-bolt';
import type { Target } from '../target';

/** What poison off a blade or an arrow takes each time, in sword blows. */
const WORTH = 1 / BLOW;
/** How long what is lit by them burns, in seconds. */
const BURNS = 1.6;
/** How long the cold off them slows someone, in seconds. */
const CHILLS = 4;
/** How many drops fall each second from one who is poisoned, off a blade, and off an arrow in the air. */
const DRIPS = { ill: 7, blade: 4, arrow: 30 };
/** The same of sparks. */
const SPARKS = { blade: 26, arrow: 90, cold: 16 };
const NO_WAY = new Vector3();
const any = () => Math.random() - 0.5;
const often = (dt: number, a: number) => Math.random() < dt * a;

/** Lets what is on the player's blade and arrows work in whoever they hit. */
export function tipping(game: Game): System {
	const { hands, pack, stage } = game;
	const ill = new Venom<Target>();
	const drops = new Drops();
	const sparks = new Motes();
	stage.world.add(drops.mesh, sparks.mesh);
	game.later.push(drops.mesh, sparks.mesh);
	game.taints = (e, of, limb, at, way) => {
		const on = Struck[e];
		if (!on || on.fallen) return;
		if (of === 'fire') {
			game.burning.kindle(on, limb, BURNS, { a: at, b: at, from: way });
			sparks.burst(at, way.clone().multiplyScalar(-0.5), 14, 1.6);
		} else if (of === 'frost') {
			game.burning.quench(on);
			game.numb.set(on, CHILLS);
			if (Enemy[e]) Enemy[e].numb = CHILLS;
			for (let i = 0; i < 14; i++) flake(at);
		} else if (takes(on)) ill.add(e, on);
	};
	const flake = (at: Vector3) => sparks.add(at.clone(), new Vector3(any() * 0.5, -0.15 - Math.random() * 0.4, any() * 0.5), 0.3 + Math.random() * 0.4, 0.008 + Math.random() * 0.01, ICE[Math.random() < 0.4 ? 0 : 1]);
	const spark = (at: Vector3) => sparks.add(at, new Vector3(any() * 0.3, 0.4 + Math.random() * 0.5, any() * 0.3), 0.2 + Math.random() * 0.3, 0.008 + Math.random() * 0.012, FIRE[Math.random() < 0.4 ? 0 : 1]);
	const drip = (at: Vector3, size: number) => drops.add(at, NO_WAY, game.ground.ground(at, 0.05, at.y), size);

	return (dt) => {
		for (const e of ill.update(dt, works)) {
			const limb = trunk(e);
			if (limb) Struck[e].cut(limb, WORTH, NO_WAY, true);
		}
		for (const [on, left] of game.numb) {
			if (left <= dt || (on as Target).fallen) game.numb.delete(on);
			else game.numb.set(on, left - dt);
		}
		if (dt) {
			for (const on of game.numb.keys() as Iterable<Target>) {
				if (!often(dt, SPARKS.cold)) continue;
				const { a, b } = on.limbs[Math.floor(Math.random() * on.limbs.length)].follow();
				flake(a.clone().lerp(b, Math.random()));
			}
			for (const [e, { of }] of ill.all) {
				if (In[e] !== here(game) || !often(dt, DRIPS.ill)) continue;
				const { a, b, r } = of.limbs[Math.floor(Math.random() * of.limbs.length)].follow();
				drip(a.clone().lerp(b, Math.random()).add(new Vector3(any(), any(), any()).setLength(r + 0.02)), 0.018 + Math.random() * 0.02);
			}
			const on = hands.armed && !hands.pole && !pack.bow ? tippedOf(pack.worn.by_slot[SWORD]) : null;
			if (on && often(dt, (on.of === 'poison' ? DRIPS : SPARKS).blade)) {
				const { base, tip } = edge(game);
				const at = base.lerp(tip, 0.3 + Math.random() * 0.7);
				if (on.of === 'fire') spark(at);
				else if (on.of === 'frost') flake(at);
				else drip(at, 0.006 + Math.random() * 0.006);
			}
			for (const { at, body, held, tipped } of game.arrows.list) {
				if (!tipped || held || body || !often(dt, (tipped === 'poison' ? DRIPS : SPARKS).arrow)) continue;
				if (tipped === 'fire') spark(at);
				else if (tipped === 'frost') flake(at);
				else drip(at.clone(), 0.01 + Math.random() * 0.012);
			}
		}
		drops.update(dt, stage.canvas.height);
		sparks.update(dt, stage.canvas.height);
	};
}
