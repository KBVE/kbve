import { Vector3, type Scene } from 'three';
import { Spray } from '../blood';
import { BOOK, written, type Caster as By, type Look } from '../book';
import { Circle } from '../circle';
import { Conjury, lamp } from '../conjury';
import { Draw, FULL } from '../draw';
import type { Glow } from '../brands';
import type { Game } from '../game';
import { spelldb } from '../rows';
import { LEAST, SPELLS, type Spell, type Written } from '../sorcery';
import { meets } from '../strike';
import { EYE } from '../walker';
import type { Seen } from './track';

const KEYED = new Map<number, Spell>(SPELLS.map((s) => [spelldb[s].key, s]));
/** The spell that has such a key, if any. */
export const spellOf = (key: number): Spell | null => KEYED.get(key) ?? null;
/** How far off what a spell is thrown at is taken to be, as the caster's own page has it, in metres. */
const AIMS = 9;
/** How little of a ball of blood is thrown. */
const DROP = 0.02;
/** How much further along a fireball may have been than it was last heard to be. */
const HEARD = 0.05;

/** Those that do what they do as they are whole, and are not let go. */
const FILLS = new Set<Spell>(SPELLS.filter((s) => (written(s) ? BOOK[s].fills : s === 'mending-light' || s === 'frost-nova')));

/** What becomes of a spell between two moments: how far it had gathered goes to nothing as it is let go, and stays whole a while once one that fills is done. */
export function turn(spell: Spell, was: number, now: number): 'throws' | 'fills' | null {
	if (FILLS.has(spell)) return was < 1 && now >= 1 ? 'fills' : null;
	return was > 0 && now <= 0 && was >= (spell === 'fireball' ? LEAST - HEARD : written(spell) ? Math.max(DROP, (BOOK[spell].least ?? 0) - HEARD) : DROP) ? 'throws' : null;
}

/** The spells of another player, which are only to be seen: what they do their own page tells of. */
export class Caster {
	private readonly seen: Conjury;
	private readonly circle: Circle;
	private blood: { draw: Draw; spray: Spray } | null = null;
	/** Those in the book that they have cast. */
	private readonly opens = new Map<Written, Look>();
	private was = 0;
	private spell: Spell = 'fireball';
	glow: Glow | null = null;

	constructor(
		private readonly game: Game,
		private readonly scene: Pick<Scene, 'add'>,
	) {
		this.seen = new Conjury(game);
		this.circle = new Circle(game);
		scene.add(...this.seen.meshes, ...this.circle.meshes);
	}

	/** `hand` is where the spell gathers, or null once they are dead. */
	update(dt: number, now: number, { spell: key, drawn, hurts, minion, pitch, x, y, yaw, z }: Seen, hand: Vector3 | null): void {
		const { game, seen } = this;
		const spell = hand ? KEYED.get(key) : undefined;
		const much = spell ? drawn : 0;
		if (spell && spell !== this.spell) [this.spell, this.was] = [spell, 0];
		const to = new Vector3(Math.sin(yaw) * Math.cos(pitch), Math.sin(pitch), Math.cos(yaw) * Math.cos(pitch)).multiplyScalar(AIMS).add(new Vector3(x, y + EYE, z));
		if (hand) {
			const way = to.sub(hand);
			if (FILLS.has(this.spell)) seen.lay({ x, y, z });
			const turns = spell ? turn(spell, this.was, much) : null;
			if (turns) this.circle.looses();
			if (turns && spell && written(spell)) {
				const by = { hand, way, foot: new Vector3(x, y, z), own: false, hurts, power: 1 };
				this.look(spell).looses(by, turns === 'fills' ? 1 : this.was);
				if (game.life.dead === null) BOOK[spell].given?.(game, by);
			} else if (turns === 'fills') spell === 'frost-nova' ? seen.freezes() : seen.mends();
			else if (turns && spell === 'fireball') seen.throws(hand, way, this.was);
			else if (much > 0 && much < 1 && !written(this.spell)) seen.gathers(this.spell, hand, now);
			this.bleeds(dt, hand, way, spell === 'blood-spike' ? much : 0, turns === 'throws');
		} else this.bleeds(dt, null, to, 0, false);
		this.was = much;
		const landed = seen.flies(dt);
		// It blackens, but lights nothing: a fern that burns hurts who is in it, and that is for the caster's page.
		if (landed && !game.outside) game.blasts.push({ at: landed.middle, normal: landed.normal, r: 0 });
		const { canvas, renderer } = game.stage;
		// Once it is done its light is the ring's.
		const high = renderer.getRenderTarget()?.height ?? canvas.height;
		const whole = FILLS.has(this.spell) && much >= 1 ? 0 : much;
		const from: By = { hand: hand ?? to, way: to, foot: new Vector3(x, y, z), own: false, hurts, power: 1 };
		this.circle.show(dt, this.spell, hand ? whole : 0, { x, y, z });
		if (spell && written(spell)) this.look(spell);
		if (minion) this.look('summon-minion');
		// While it is called again its own coming up is what is seen.
		if (spell !== 'summon-minion' || much <= 0) this.opens.get('summon-minion')?.stays?.(minion, from);
		const shines = [seen.show(dt, now, high, this.spell, whole, from.hand), ...[...this.opens].map(([s, l]) => l.show(dt, now, from, s === this.spell ? whole : 0, high))].reduce((a, b) => (b && (!a || b.much > a.much) ? b : a), null);
		this.glow = shines && lamp(shines);
	}

	/** How far round their body is turned by what they cast, in radians. */
	get turned(): number {
		for (const { turned } of this.opens.values()) if (turned) return turned;
		return 0;
	}

	/** One that is in the book, as they cast it. */
	private look(s: Written): Look {
		const has = this.opens.get(s);
		if (has) return has;
		const look = BOOK[s].look(this.game);
		this.scene.add(...look.meshes);
		this.opens.set(s, look);
		return look;
	}

	/** Holds as much blood over their hand as they have gathered, and throws it. */
	private bleeds(dt: number, hand: Vector3 | null, way: Vector3, much: number, throws: boolean): void {
		const { game } = this;
		if (much > 0 && !this.blood) {
			// Its drops are gone where they land, or the player could draw on them.
			const spray = new Spray((from, to) => game.struck(from, to), { add: () => {} });
			this.blood = { draw: new Draw(() => null, () => spray), spray };
			this.scene.add(this.blood.draw.ball, spray.mesh);
		}
		if (!this.blood) return;
		const { draw, spray } = this.blood;
		if (hand && much > 0) {
			draw.call(hand, way);
			if (draw.calling) draw.volume = much * FULL;
		} else if (draw.calling) {
			if (!throws) draw.volume = 0;
			draw.release(way);
		}
		draw.update(dt, hand ?? draw.centre, (from, to, r) => {
			const wall = game.struck(from, to);
			const met = meets(game, from, wall?.at ?? to, r);
			return met ? { at: met.on.at, normal: from.clone().sub(to).normalize() } : wall;
		});
		spray.update(dt);
	}

	dispose(): void {
		this.seen.dispose();
		this.circle.dispose();
		for (const look of this.opens.values()) {
			for (const m of look.meshes) m.removeFromParent();
			look.dispose();
		}
		this.blood?.draw.dispose();
		this.blood?.spray.dispose();
	}
}
