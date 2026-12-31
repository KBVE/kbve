// After Small Magic (patch.gg/blendi/small-magic, by permission of its makers); see apps/chuckrpg/THIRD-PARTY.md.
import { GATHERS, type Spell } from './sorcery';

/** Those that are laid on someone or called, and do not push the hand back. */
const GENTLE = new Set<Spell>(['mending-light', 'heal', 'holy-shield', 'barrier', 'summon-minion', 'rally', 'enrage', 'raise-dead', 'dismiss']);
/** How far the view is thrown up as a spell is let go, in radians: one that is laid on, one thrown at once, and one that was gathered. */
const KICKS = { gentle: 0.006, quick: 0.012, gathered: 0.02 };

/** How far the view is thrown up as `spell` is let go, gathered as far as `much`. */
export const kick = (spell: Spell, much = 1): number => (GENTLE.has(spell) ? KICKS.gentle : GATHERS[spell] > 0.6 ? KICKS.gathered * much : KICKS.quick);

/** How long before the hand is free or the spell has rested a press is kept and not refused, in seconds. */
export const EARLY = 0.4;

/** A press that came a moment too early, kept until the spell can be cast. */
export class Kept {
	private held: { spell: Spell; at: number } | null = null;

	/** Keeps the press if the spell is free in `wait` seconds and that is soon. */
	press(spell: Spell, now: number, wait: number): boolean {
		this.held = wait > 0 && wait <= EARLY ? { spell, at: now } : null;
		return this.held !== null;
	}

	/** Whether the one kept is to be cast now, which it is once. One kept for too long, or of another spell than is chosen by then, is dropped. */
	due(spell: Spell, now: number, wait: number): boolean {
		const { held } = this;
		if (!held) return false;
		const lost = held.spell !== spell || now - held.at > EARLY * 2;
		if (!lost && wait > 0) return false;
		this.held = null;
		return !lost;
	}
}
