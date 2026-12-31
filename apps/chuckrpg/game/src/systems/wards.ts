import { Vector3 } from 'three';
import { Bolts } from '../bolt';
import type { Game, System } from '../game';
import { LOCKS, lockOf } from '../lock';
import { PROPS, type Prop } from '../props';
import { ARCANE, Motes } from '../sorcery';
import { Shell } from '../spells/barrier';
import { TRAPS, Temper, type Trap } from '../ward';
import { words } from '../words';
import { emptied } from './thieving';

/** How many are drawn at once; from how near one is seen, and is seen plainly, in metres; and how bright it stands when nothing touches it. */
const MOST = 3;
const FAR = 7;
const PLAIN = 3;
const RESTS = 0.3;
/** How wide and high it stands about a chest, by half, in metres. */
const ABOUT = { w: PROPS.chest.w * 0.92, h: PROPS.chest.h * 1.25 };
/** How long a blow is seen on it, how long it glows after, and how long it takes to go once the lock is open, in seconds. */
const RINGS = 0.55;
const GLOWS = 1.6;
const FADES = 0.8;
/** How long before the same is said again, in seconds. */
const SAYS = 4;
/** How soon whoever is thrown back stands again, per second. */
const DRAG = 7;
const EYES = 1.2;

interface Seen {
	shell: Shell;
	p: Prop | null;
	/** Since it was last struck, and since it began to go, in seconds. */
	struck: number;
	gone: number;
}

/** The force about each locked chest: it throws back what strikes it, and now and then more than that. */
export function wards(game: Game): System {
	const { feet, life, mana, pack, stage, warren } = game;
	const bolts = new Bolts();
	const motes = new Motes();
	const all: Seen[] = Array.from({ length: MOST }, () => ({ shell: new Shell(), p: null, struck: Infinity, gone: 0 }));
	const tempers = new Map<string, Temper>();
	const thrown = new Vector3();
	const [middle, way] = [new Vector3(), new Vector3()];
	let [clock, said] = [0, -Infinity];
	for (const mesh of [bolts.mesh, motes.mesh, ...all.map((s) => s.shell.mesh)]) {
		stage.world.add(mesh);
		game.later.push(mesh);
	}
	for (const { shell } of all) {
		shell.mesh.scale.set(ABOUT.w, ABOUT.h, ABOUT.w);
		shell.uniforms.uUp.value = 1;
	}

	const heart = (p: Prop): Vector3 => middle.set(p.x, (p.y ?? 0) + PROPS.chest.h / 2, p.z);

	function answers(trap: Trap, p: Prop): void {
		const { says, throws, worth } = TRAPS[trap];
		const much = worth[LOCKS.indexOf(lockOf(p)!)];
		const from = heart(p).clone();
		way.set(feet.x - p.x, 0, feet.z - p.z).normalize();
		thrown.copy(way).multiplyScalar(throws);
		game.jolt.set(0.1, 0, (Math.random() < 0.5 ? -1 : 1) * 0.06);
		const to = new Vector3(feet.x, feet.y + EYES * 0.75, feet.z);
		if (trap === 'jolt') {
			bolts.strike(from, to, 0.09);
			// It is a warning, and never what kills.
			life.hurt(Math.min(pack.soften(much), life.now - 1));
		} else {
			mana.spend(Math.min(much, mana.now));
			for (let i = 0; i < 40; i++) {
				const at = to.clone().add(new Vector3(Math.random() - 0.5, Math.random() - 0.5, Math.random() - 0.5).multiplyScalar(0.6));
				const long = 0.35 + 0.4 * Math.random();
				motes.add(at, from.clone().sub(at).divideScalar(long), long, 0.012 + 0.012 * Math.random(), ARCANE[i % 2]);
			}
		}
		pack.news.push(words(says));
	}

	warren.warded = (p) => p.kind === 'chest' && warren.standing(p) && !emptied(game, p) && lockOf(p) !== null;
	warren.rebuffs = (p, on, to) => {
		const own = all.find((s) => s.p?.id === p.id) ?? all.find((s) => !s.p) ?? all[0];
		if (own.p?.id !== p.id) Object.assign(own, { p, gone: 0 });
		own.struck = 0;
		heart(p);
		own.shell.uniforms.uWay.value.copy(on).sub(middle).normalize();
		for (let i = 0; i < 14; i++) motes.add(on.clone(), new Vector3(Math.random() - 0.5, Math.random() * 0.8, Math.random() - 0.5).multiplyScalar(2).addScaledVector(to, -1.2), 0.25 + 0.3 * Math.random(), 0.01 + 0.01 * Math.random(), ARCANE[i % 2], 5);
		if (!tempers.has(p.id)) tempers.set(p.id, new Temper(lockOf(p)!));
		const trap = life.dead === null ? tempers.get(p.id)!.struck(clock) : null;
		if (trap) answers(trap, p);
		else if (clock - said > SAYS) {
			pack.news.push(words('lock.warded'));
			said = clock;
		}
	};

	return (dt) => {
		clock += dt;
		if (thrown.lengthSq() > 0.01) {
			feet.x += thrown.x * dt;
			feet.z += thrown.z * dt;
			thrown.multiplyScalar(life.dead === null ? Math.exp(-dt * DRAG) : 0);
		}
		const near = warren.props(feet, FAR).filter((p) => p.kind === 'chest' && warren.warded(p) && Math.hypot(p.x - feet.x, p.z - feet.z) < FAR);
		near.sort((a, b) => Math.hypot(a.x - feet.x, a.z - feet.z) - Math.hypot(b.x - feet.x, b.z - feet.z));
		for (const p of near.slice(0, MOST)) {
			if (all.some((s) => s.p?.id === p.id)) continue;
			const free = all.find((s) => !s.p);
			if (free) Object.assign(free, { p, struck: Infinity, gone: 0 });
		}
		for (const s of all) {
			const { mesh, uniforms } = s.shell;
			mesh.visible = false;
			if (!s.p) continue;
			const off = Math.hypot(s.p.x - feet.x, s.p.z - feet.z);
			s.struck += dt;
			s.gone = warren.warded(s.p) ? 0 : s.gone + dt;
			if (s.gone > FADES || off > FAR) {
				s.p = null;
				continue;
			}
			mesh.visible = true;
			mesh.position.copy(heart(s.p));
			uniforms.uRings.value = Math.min(1, s.struck / RINGS);
			uniforms.uFades.value = s.gone ? Math.max(0.001, s.gone / FADES) : 0;
			const rests = RESTS * (1 - Math.max(0, (off - PLAIN) / (FAR - PLAIN)));
			uniforms.uMuch.value = rests + (1 - rests) * Math.max(0, 1 - s.struck / GLOWS, s.gone ? 1 : 0);
		}
		const high = stage.renderer.domElement.height;
		bolts.update(dt, high);
		motes.update(dt, high);
	};
}
