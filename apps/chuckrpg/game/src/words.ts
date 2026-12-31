import english from '../../../../schemas/i18n/locales/en/game.chuckrpg.json';
import named from '../../../../schemas/i18n/locales/locales.json';

type Node = { [key: string]: string | Node };
type Form = 'zero' | 'one' | 'two' | 'few' | 'many' | 'other';
type Leaves<T, P extends string = ''> = { [K in keyof T & string]: T[K] extends string ? `${P}${K}` : Leaves<T[K], `${P}${K}.`> }[keyof T & string];
/** A name in the English catalog. One with a form for each count is asked for without it. */
export type Word = Leaves<typeof english> extends infer K ? (K extends `${infer Family}_${Form}` ? Family : K) : never;
export type Slots = Record<string, string | number>;
export type Catalog = Record<string, string>;

const KEY = 'psx.language';

/** Nested names as one list, with dots between. */
export const flat = (of: Node, under = ''): Catalog =>
	Object.assign({}, ...Object.entries(of).map(([k, v]) => (typeof v === 'string' ? { [under + k]: v } : flat(v, `${under}${k}.`))));

const files = import.meta.glob<Node>('../../../../schemas/i18n/locales/*/game.chuckrpg.json', { eager: true, import: 'default' });
const catalogs = new Map(Object.entries(files).map(([path, of]) => [path.split('/').at(-2)!, flat(of)]));
const ENGLISH = flat(english);

/** The languages the game is in, by their own names. */
export const languages: { code: string; name: string }[] = named.filter(({ code }) => catalogs.has(code));

/** The first of those wanted that there is, by its whole tag or by the language alone. */
export const choose = (wanted: readonly (string | null | undefined)[], there: readonly string[]): string =>
	wanted.flatMap((w) => (w ? [w, w.split('-')[0]] : [])).find((w) => there.includes(w)) ?? 'en';

/** What a catalog has for a name, or English where it has nothing, with its slots filled. */
export function worded(catalog: Catalog, code: string, key: string, slots: Slots = {}): string {
	const find = (of: Catalog, tongue: string) => of[key] ?? (typeof slots.count === 'number' ? (of[`${key}_${new Intl.PluralRules(tongue).select(slots.count)}`] ?? of[`${key}_other`]) : undefined);
	const text = find(catalog, code) ?? find(ENGLISH, 'en') ?? key;
	return text.replace(/\{\{\s*(\w+)\s*\}\}/g, (whole, slot: string) => (slot in slots ? String(slots[slot]) : slot === 'government' ? worded(catalog, code, slot) : whole));
}

/** A browser may refuse even to be asked. */
function remembered(): string | null {
	try {
		return localStorage.getItem(KEY);
	} catch {
		return null;
	}
}

let code = typeof document === 'undefined' ? 'en' : choose([new URLSearchParams(location.search).get('lang'), remembered(), ...navigator.languages], [...catalogs.keys()]);

export const language = (): string => code;

const rows = import.meta.glob<Catalog>('./said/*.json', { import: 'default' });
let spoken: Catalog = {};
/** Fetches what the names, descriptions and lines of the rows are in the language that is spoken. */
export async function learn(): Promise<void> {
	const [of, file] = [code, rows[`./said/${code}.json`]];
	const got = file ? await file().catch(() => ({})) : {};
	if (of === code) spoken = got;
}
/** A text of the rows, which have them in English, in the player's language. */
export const gloss = (text: string): string => spoken[text] ?? text;

/** Has the game speak another language from here on, and remembers it. */
export function speak(to: string): void {
	code = to;
	document.documentElement.lang = to;
	void learn();
	try {
		localStorage.setItem(KEY, to);
	} catch {
		// It is spoken until the page is left.
	}
}

/** Something the player reads, in their language. To be asked for when it is shown, since that can change. */
export const words = (key: Word, slots?: Slots): string => worded(catalogs.get(code) ?? ENGLISH, code, key, slots);
/** Whether there is anything under a name that was put together. */
export const isWord = (key: string): key is Word => key in ENGLISH || `${key}_other` in ENGLISH;
