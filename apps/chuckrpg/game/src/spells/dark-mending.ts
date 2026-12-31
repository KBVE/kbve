import { Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { Cards } from '../cards';
import { raised } from '../corpse';
import { Struck, type Game } from '../game';
import { RISEN } from '../risen';
import { spelldb } from '../rows';
import { smite, trunk } from '../smite';
import { BLOOD, BLOW, SHADOW } from '../sorcery';
import type { Target } from '../target';
import { EYE } from '../walker';
import { share } from './laid';
import { seen } from './ignite';
import { Plain } from './plain';

const ROW = spelldb['dark-mending'];
const WORTH = ROW.power / BLOW;
/** How far beside whoever is looked at the look may pass, and how far on another's page, in metres. */
const LOOSELY = 0.22;
const ABOUT = 0.6;
/** How long life is seen to run from the one to the others, in seconds, and how high it arcs, in metres. */
const RUNS = 0.75;
const ARCS = 0.7;
/** How many points the dead are mended by for each that is drained. */
const GIVES = 2;
const DARK = [0.42, 0.03, 0.07] as const;
const any = () => Math.random() - 0.5;

/** What of `power` points each of so many of the dead is mended by. */
export const each = (power: number, many: number): number => (many ? power / many : 0);

class Draining extends Plain implements Look {
	/** Whom the player's own is meant for, chosen as it was begun. */
	marks: number | null = null;
	private runs: { from: Target; to: Target[]; t: number } | null = null;
	private readonly life = new Cards(150);

	constructor(private readonly game: Game) {
		super(SHADOW);
		this.meshes.push(this.life.mesh);
	}

	override looses(by: Caster, much: number): void {
		super.looses(by, much);
		const { game } = this;
		const eye = by.foot.clone().setY(by.foot.y + EYE);
		const e = by.own ? this.marks : seen(game, eye, by.hand.clone().add(by.way).sub(eye), ABOUT);
		if (e === null || !Struck[e]) return;
		const to: Target[] = by.own ? raised(game).map((r) => r.of) : [...RISEN.keys()].filter((foe) => !foe.fallen && foe.at.distanceTo(by.foot) < ROW.range * 2);
		this.runs = { from: Struck[e], to, t: 0 };
	}

	override show(dt: number, now: number, by: Caster, much: number, high: number): Shine | null {
		const { life, runs } = this;
		let shine = super.show(dt, now, by, much, high);
		if (runs) {
			runs.t += dt / RUNS;
			const from = runs.from.middle;
			for (const one of dt ? runs.to : []) {
				const to = one.middle;
				for (let i = 0; i < dt * 170 + Math.random() - 1; i++) {
					// What is drawn out goes over in an arc, from red to the green of the dead.
					const k = Math.min(1, runs.t * (0.5 + Math.random() * 0.6));
					const at = from.clone().lerp(to, k);
					at.y += Math.sin(k * Math.PI) * ARCS;
					at.add(new Vector3(any(), any(), any()).multiplyScalar(0.16));
					life.add('smoke', at, to.clone().sub(from).multiplyScalar(0.5), 0.4, 0.17, k < 0.5 ? DARK : [0.12, 0.42, 0.3], { grows: 0.6, much: 0.7 });
					if (i === 0) life.add('star', at, to.clone().sub(from).multiplyScalar(0.7), 0.35, 0.08, k < 0.5 ? BLOOD[1] : SHADOW[0]);
				}
			}
			shine = { at: from, reach: 5, tint: SHADOW[1], much: 1.4 * Math.max(0, 1 - runs.t) };
			if (runs.t >= 1) this.runs = null;
		}
		life.update(dt);
		return shine;
	}

	override dispose(): void {
		super.dispose();
		this.life.mesh.geometry.dispose();
		this.life.mesh.material.dispose();
	}
}

export const darkMending: Page<Draining> = {
	fills: true,
	stands: false,
	look: (game) => new Draining(game),
	does: (game, look) => ({
		no() {
			if (!raised(game).length) return 'news.mend_none';
			const { camera } = game.stage;
			look.marks = seen(game, camera.position, camera.getWorldDirection(new Vector3()), LOOSELY, undefined, ROW.range);
			return look.marks === null ? 'news.unseen' : null;
		},
		looses({ power }) {
			const e = look.marks;
			const limb = e === null || !Struck[e] ? undefined : trunk(e);
			if (e === null || !limb || Struck[e].fallen) return;
			const { middle } = Struck[e];
			smite(game, e, limb, middle, middle.clone().sub(game.stage.camera.position).setY(0).normalize(), WORTH * power, 'necromancy');
			const own = raised(game);
			for (const r of own) r.mends(share(each(ROW.power * power * GIVES, own.length)));
		},
	}),
};
