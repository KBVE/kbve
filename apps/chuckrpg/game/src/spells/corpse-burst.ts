import { Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { Cards } from '../cards';
import { corpses, inView, left, limbsOf, raised, rend, towards, type Corpse } from '../corpse';
import { FULL } from '../draw';
import { Struck, type Game } from '../game';
import { TILES, Tile } from '../room';
import { RISEN } from '../risen';
import { spelldb } from '../rows';
import { Shards } from '../shards';
import { about, smite, trunk } from '../smite';
import { BLOOD, BLOW, Motes, SHADOW } from '../sorcery';
import { shatter } from '../systems/spell';
import { words } from '../words';

const ROW = spelldb['corpse-burst'];
const WORTH = ROW.power / BLOW;
/** What is left of it at the edge of its reach. */
const EDGE = ROW.splash.edge;
/** How long its light is seen, in seconds. */
const FLASH = 0.45;
/** How much blood is thrown out of a body, in cubic metres, and in how many gouts. */
const SPILLS = FULL * 0.6;
const GOUTS = 4;
/** The mist a body goes up in, and what is rotten of it. Unlike light these are seen by day. */
const MIST = [0.62, 0.05, 0.05] as const;
const ROT = [0.1, 0.3, 0.2] as const;
const any = () => Math.random() - 0.5;

/** What it does to someone `far` metres off, as a share of what it does to who stands on it. */
export const falls = (far: number): number => 1 - (1 - EDGE) * Math.min(1, far / ROW.radius);

const fuel = (of: Corpse) => limbsOf(...left(of)).length > 0;

/** The body the player looks at that can be burst: one that lies, or one of their own who is up. */
function aimed(game: Game): Corpse | null {
	const { camera } = game.stage;
	return towards(camera.position, camera.getWorldDirection(new Vector3()), ROW.range, [...corpses(game, fuel), ...raised(game).map((r) => r.of)].filter((of) => inView(game, of)), (of) => of.middle);
}

class Burst implements Look {
	readonly meshes;
	/** What is burst, chosen as it gathers. */
	target: Corpse | null = null;
	private readonly motes = new Motes();
	private readonly cards = new Cards(120);
	private readonly chips: Shards;
	private readonly at = new Vector3();
	private t = 1;

	constructor(private readonly game: Game) {
		this.chips = new Shards(game.stuff.uniforms.map.value, TILES);
		this.meshes = [this.motes.mesh, this.cards.mesh, this.chips.mesh];
	}

	private find({ hand, own, way }: Caster): Corpse | null {
		if (own) return aimed(this.game);
		const up = [...RISEN.keys()].filter((of) => !of.fallen);
		return towards(hand, way, ROW.range, [...corpses(this.game, fuel), ...up], (foe) => foe.middle);
	}

	looses(by: Caster): void {
		// On another's page the body may have been heard to come apart before the spell was seen let go.
		this.target = this.find(by) ?? this.target;
		if (!this.target) return;
		const { at, cards, chips, game, motes } = this;
		at.copy(this.target.middle);
		this.t = 0;
		chips.floor = game.ground.ground(at, 0.1, at.y);
		chips.burst(at, new Vector3(0, 1.6, 0), 30, Tile.bone, 1.1);
		cards.add('glow', at, new Vector3(), 0.35, 1.6, SHADOW[1], { grows: 2.6 });
		cards.add('glow', at, new Vector3(), 0.22, 0.9, SHADOW[0], { grows: 2 });
		for (let i = 0; i < 34; i++) {
			const a = (i / 34) * Math.PI * 2 + any() * 0.3;
			const low = i % 2 === 0;
			const fast = low ? ROW.radius * (1.6 + Math.random() * 0.8) : 0.6 + Math.random() * 1.6;
			const goes = new Vector3(Math.cos(a) * fast, low ? 0.25 : 1.2 + Math.random() * 2.2, Math.sin(a) * fast);
			const from = at.clone().add(new Vector3(any() * 0.4, 0.15 + Math.random() * 0.3, any() * 0.4));
			cards.add('smoke', from, goes, low ? 0.75 : 0.9 + Math.random() * 0.5, 0.5 + Math.random() * 0.3, i % 5 === 0 ? ROT : MIST, { drag: low ? 2.6 : 1.6, falls: low ? 0 : 2.5, grows: 2.8, much: low ? 0.5 : 0.75 });
			if (this.target.bleeds) cards.add('spark', from, new Vector3(Math.cos(a) * (3 + Math.random() * 4), 2 + Math.random() * 4, Math.sin(a) * (3 + Math.random() * 4)), 0.5 + Math.random() * 0.4, 0.09, BLOOD[1], { falls: 11 });
		}
		for (let i = 0; i < 90; i++) {
			const a = Math.random() * Math.PI * 2;
			const flat = i < 45;
			const fast = flat ? ROW.radius * (1.7 + Math.random() * 0.5) : 1 + Math.random() * 3;
			motes.add(at, new Vector3(Math.cos(a) * fast, flat ? 0.4 + Math.random() * 0.5 : 2 + Math.random() * 3.5, Math.sin(a) * fast), flat ? 0.55 : 0.5 + Math.random() * 0.5, 0.016 + Math.random() * 0.022, i % 3 ? BLOOD[1] : SHADOW[i % 2], flat ? 0.5 : 7);
		}
	}

	show(dt: number, now: number, by: Caster, much: number, high: number): Shine | null {
		const { at, cards, chips, game, motes } = this;
		let shine: Shine | null = null;
		if (much > 0 && much < 1) {
			// The one last looked at stays meant, for a look that strays before it is whole.
			this.target = this.find(by) ?? this.target;
			if (this.target) {
				const { middle } = this.target;
				if (dt && Math.random() < dt * (30 + 90 * much)) {
					const off = new Vector3(any(), any() * 0.6, any()).setLength(0.7 - 0.4 * much);
					motes.add(middle.clone().add(off), off.multiplyScalar(-2.4), 0.3, 0.012 + 0.014 * much * Math.random(), Math.random() < 0.6 ? BLOOD[1] : SHADOW[1]);
				}
				// It beats, and faster the nearer it is to going.
				shine = { at: middle.setY(middle.y + 0.4), reach: 4, tint: SHADOW[1], much: much * (0.7 + 0.5 * Math.sin(now * (10 + 30 * much))) };
			}
		}
		if (this.t < 1) {
			this.t += dt / FLASH;
			shine = { at: at.clone().setY(at.y + 0.5), reach: 9, tint: SHADOW[1], much: 2.6 * Math.max(0, 1 - this.t) ** 2 };
		}
		if (much <= 0 && this.t >= 1) this.target = null;
		motes.update(dt, high);
		cards.update(dt);
		chips.update(dt, game.stage.camera.position);
		return shine;
	}

	dispose(): void {
		for (const { geometry, material } of [this.motes.mesh, this.cards.mesh, this.chips.mesh]) {
			geometry.dispose();
			for (const m of [material].flat()) m.dispose();
		}
	}
}

export const corpseBurst: Page<Burst> = {
	fills: true,
	stands: false,
	look: (game) => new Burst(game),
	does: (game, look) => ({
		no: () => (aimed(game) === null ? 'news.burst_none' : null),
		looses({ power }) {
			const foe = look.target;
			const up = raised(game).find((r) => r.of === foe);
			if (!foe || !(up || corpses(game).includes(foe))) return void game.pack.news.push(words('news.burst_none'));
			const { middle: at } = foe;
			const foot = { x: at.x, z: at.z, y: game.ground.ground(at, 0.1, at.y) };
			const near = about(game, foot, ROW.radius);
			up?.falls();
			for (const limb of limbsOf(...left(foe))) {
				const a = Math.random() * Math.PI * 2;
				rend(game, foe, limb, new Vector3(Math.cos(a) * 3, 3 + Math.random() * 2, Math.sin(a) * 3));
			}
			if (foe.bleeds) for (let i = 0; i < GOUTS; i++) {
				const a = ((i + Math.random()) / GOUTS) * Math.PI * 2;
				game.spray.shed(at, new Vector3(Math.cos(a) * 2, 2.4, Math.sin(a) * 2), 1.6, SPILLS / GOUTS);
			}
			for (const n of near) {
				const limb = trunk(n);
				if (!limb) continue;
				const to = Struck[n].middle;
				const way = to.clone().sub(at).setY(0);
				const far = way.length();
				smite(game, n, limb, to, far > 1e-3 ? way.normalize() : way.set(0, 0, 1), WORTH * power * falls(far), 'necromancy');
			}
			if (!game.outside) shatter(game, null, at, new Vector3(0, 0, 1), ROW.radius * 0.5, 1);
		},
	}),
};
