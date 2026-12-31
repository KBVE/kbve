import { offers } from './online/zone';
import type { Screen } from './screens';
import { language, languages, speak, words } from './words';

const KEY = 'psx.settings';
/** How fast the view follows the mouse, by name. */
const SPEEDS = [['slowest', 0.45], ['slow', 0.7], ['normal', 1], ['fast', 1.5], ['fastest', 2.2]] as const;

export interface Settings {
	/** Which of `SPEEDS`. */
	look: number;
	/** Whether the view goes down as the mouse goes up. */
	flips: boolean;
	/** Whether frames a second are shown. */
	fps: boolean;
	/** Whether a sound is made when someone says something in the chat. */
	chime: boolean;
	/** Whether a guest keeps the valley to themself, though it could be shared with everyone else who is out there. */
	alone: boolean;
}
export const USUAL: Readonly<Settings> = { look: 2, flips: false, fps: true, chime: true, alone: false };

/** What was kept, as far as it can be used. */
export function settled(text: string | null): Settings {
	const made = { ...USUAL };
	try {
		const had = JSON.parse(text ?? 'null') as Partial<Settings> | null;
		if (Number.isInteger(had?.look) && SPEEDS[had!.look!]) made.look = had!.look!;
		for (const name of ['flips', 'fps', 'chime', 'alone'] as const) if (typeof had?.[name] === 'boolean') made[name] = had[name];
	} catch {
		// What cannot be read is as if it were not there.
	}
	return made;
}

/** A browser may refuse even to be asked. */
const tries = <T>(what: () => T): T | null => {
	try {
		return what();
	} catch {
		return null;
	}
};

export const settings = settled(tries(() => localStorage.getItem(KEY)));

/** How far the view turns for one dot of the mouse, across and up, in radians. */
export const turns = ({ look, flips } = settings): [across: number, up: number] => {
	const much = 0.0024 * SPEEDS[look][1];
	return [much, flips ? -much : much];
};

/** `held` is whether an account's character is played, which always is online. */
export const preferences = (of: Settings = settings, held = false): Screen => ({
	heading: words('screens.settings'),
	rows: [
		...(languages.length > 1 ? [{ does: 'set language', name: words('settings.language'), value: languages.find((l) => l.code === language())!.name }] : []),
		{ does: 'set look', name: words('settings.speed'), value: words(`settings.speeds.${SPEEDS[of.look][0]}`) },
		{ does: 'set flips', name: words('settings.look'), value: of.flips ? words('settings.look_reversed') : words('settings.look_normal') },
		{ does: 'set fps', name: words('settings.frames'), value: of.fps ? words('settings.on') : words('settings.off') },
		{ does: 'set chime', name: words('settings.chime'), value: of.chime ? words('settings.on') : words('settings.off') },
		...(offers && !held ? [{ does: 'set alone', name: words('settings.online'), value: of.alone ? words('settings.off') : words('settings.on') }] : []),
		{ does: 'controls', name: words('screens.controls') },
		{ does: 'credits', name: words('screens.credits') },
		{ does: 'back', name: words('screens.back') },
	],
	back: 'back',
});

/** Has the next value of one of them, or the one before it, and keeps that. */
export function change(name: string, by = 1, of: Settings = settings): void {
	if (name === 'language') return speak(languages[(languages.findIndex((l) => l.code === language()) + by + languages.length) % languages.length].code);
	if (name === 'look') of.look = (of.look + by + SPEEDS.length) % SPEEDS.length;
	if (name === 'flips' || name === 'fps' || name === 'chime' || name === 'alone') of[name] = !of[name];
	tries(() => localStorage.setItem(KEY, JSON.stringify(of)));
}
