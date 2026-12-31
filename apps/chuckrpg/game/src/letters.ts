import ALAGARD from './fonts/alagard.ttf?url';
import HINDI from './fonts/hindi.woff2?url';
import SMALL_HINDI from './fonts/small-hindi.woff2?url';
import TEN_CYRILLIC from './fonts/small-10-cyrillic.woff2?url';
import TEN_JAPANESE from './fonts/small-10-japanese.woff2?url';
import TEN_LATIN from './fonts/small-10-latin.woff2?url';
import TWELVE_CYRILLIC from './fonts/small-12-cyrillic.woff2?url';
import TWELVE_JAPANESE from './fonts/small-12-japanese.woff2?url';
import TWELVE_LATIN from './fonts/small-12-latin.woff2?url';

/** The faces, each in files that are fetched once a letter of theirs is asked for. */
const LATIN = 'U+20-17F, U+2010-203A, U+2190-2193';
const CYRILLIC = 'U+370-52F';
const DEVANAGARI = 'U+900-97F, U+A8E0-A8FF, U+200C-200D, U+25CC';
const JAPANESE = 'U+2E80-9FFF, U+FF00-FFEF';
const FACES: [family: string, url: string, letters: string][] = [
	['Alagard', ALAGARD, 'U+20-7E'],
	['Small 12', TWELVE_LATIN, LATIN], ['Small 12', TWELVE_CYRILLIC, CYRILLIC], ['Small 12', TWELVE_JAPANESE, JAPANESE],
	['Small 10', TEN_LATIN, LATIN], ['Small 10', TEN_CYRILLIC, CYRILLIC], ['Small 10', TEN_JAPANESE, JAPANESE],
	['Seven Fifteen', HINDI, `U+20-7E, ${DEVANAGARI}, U+2010-2027, U+D7, U+B7`],
	['Small Hindi', SMALL_HINDI, DEVANAGARI],
];

/** How a text is written: in what face, and how large that is in pixels where each dot of it is one, and how many pixels a dot is here. */
export interface Hand {
	of: 'title' | 'small' | 'hindi';
	/** Its own size, at which its dots are pixels. */
	size: number;
	times: number;
}

/** Seven Fifteen has 2048 to its em, and 818 to seven dots. */
const SEVEN = (2048 * 7) / 818;
/** From what size on a text is in the title's letters, twice them, and three times. */
const [TITLE, TWICE, THRICE] = [13, 20, 40];
/** Seven Fifteen is 19 dots high with all its marks, more than there is between lines of smaller text. */
const HEADS = 15;
/** What a dot is lost in, where it is over a vowel in Seven Fifteen, so that another word is read. */
const LOST = /[\u093f\u0940\u0945-\u094c]\u0902/;

/** What stands over or under a letter of the title's, dot by dot, by the mark Unicode takes it apart into. */
const MARKS: Record<string, readonly string[]> = {
	'\u0300': ['##..', '.##.'],
	'\u0301': ['..##', '.##.'],
	'\u0302': ['.##.', '#..#'],
	'\u0303': ['.#.#', '#.#.'],
	'\u0308': ['#..#', '#..#'],
	'\u0327': ['.#.', '.##', '##.'],
};
/** What the title's letters have none of, and what they write instead. */
const INSTEAD: Record<string, string> = { '’': "'", '‘': "'", '“': '"', '”': '"', '…': '...', '–': '-', '—': '-', '×': 'x', '\u00a0': ' ' };
/** The two that are others stood on their heads. */
const TURNED: Record<string, string> = { '¿': '?', '¡': '!' };

/** A letter of the title's: the plain one it is made from, what goes over or under it, and whether it stands on its head; or null if it cannot be made. */
export function made(letter: string): { from: string; mark?: string; turned?: boolean } | null {
	if (/^[ -~]$/.test(letter)) return { from: letter };
	if (letter in TURNED) return { from: TURNED[letter], turned: true };
	const [from, mark, more] = letter.normalize('NFD');
	return mark && !more && /^[a-z]$/i.test(from) && mark in MARKS ? { from, mark } : null;
}

const plain = (text: string): string => text.normalize('NFC').replace(/[’‘“”…–—×\u00a0]/g, (c) => INSTEAD[c]);

/** How a text asked for so large is written: the title's letters are only for what they have all of. */
export function hand(text: string, size: number): Hand {
	const times = size >= THRICE ? 3 : size >= TWICE ? 2 : 1;
	if (size >= HEADS && /[\u0900-\u097f]/.test(text) && !LOST.test(text) && /^[ -~\u0900-\u097f\u2010-\u2027]*$/.test(text)) return { of: 'hindi', size: SEVEN, times };
	if (size >= TITLE && [...plain(text)].every(made)) return { of: 'title', size: 16, times };
	return { of: 'small', size: size <= 10 ? 10 : 12, times };
}

const font = ({ of, size }: Hand): string =>
	of === 'title' ? `${size}px Alagard, Georgia, serif` : of === 'hindi' ? `${size}px "Seven Fifteen", sans-serif` : `${size}px "Small ${size}", "Small Hindi", Tahoma, sans-serif`;

/** Goes up whenever letters have come that were not there when they were asked for: what was written before that is to be written again. */
export let come = 0;

/** Has the page know the faces, and waits for those a language is written in. None that fails to come keeps the game from starting. */
export async function fetchLetters(language: string): Promise<void> {
	for (const [family, url, unicodeRange] of FACES) document.fonts.add(new FontFace(family, `url(${url})`, { unicodeRange }));
	document.fonts.addEventListener('loadingdone', () => come++);
	const sample = language === 'ja' ? 'aあ' : 'a';
	const wants = [['16px Alagard', 'a'], ['12px "Small 12"', sample], ['10px "Small 10"', sample], ...(language === 'hi' ? [['16px "Seven Fifteen"', 'aअ'], ['12px "Small Hindi"', 'अ']] : [])];
	const all = Promise.all(wants.map(([face, text]) => document.fonts.load(face, text))).catch(() => {});
	await Promise.race([all, new Promise((stop) => setTimeout(stop, 4000))]);
}

/** Where a dot is. */
interface Dots {
	width: number;
	height: number;
	/** How far down what the letters stand on is. */
	foot: number;
	on: Uint8Array;
}

const [OVER, UNDER] = [21, 7];
let sheet: CanvasRenderingContext2D | null = null;
const pen = (): CanvasRenderingContext2D => (sheet ??= document.createElement('canvas').getContext('2d', { willReadFrequently: true })!);

function measure(text: string, by: Hand): number {
	const g = pen();
	g.font = font(by);
	return Math.ceil(g.measureText(text).width);
}

/** A text as the face has it. */
function dots(text: string, by: Hand): Dots {
	const g = pen();
	const [width, height] = [measure(text, by) + 1, OVER + UNDER];
	if (g.canvas.width < width || g.canvas.height < height) [g.canvas.width, g.canvas.height] = [Math.max(256, width), height];
	g.clearRect(0, 0, g.canvas.width, g.canvas.height);
	g.font = font(by);
	g.fillText(text, 0, OVER);
	const { data } = g.getImageData(0, 0, width, height);
	return { width, height, foot: OVER, on: Uint8Array.from({ length: width * height }, (_, i) => (data[i * 4 + 3] < 105 ? 0 : 1)) };
}

const letters = new Map<string, Dots & { long: number }>();
/** The first row from the top that has a dot, and the last. */
const rows = ({ on, width, height }: Dots): [number, number] => {
	const has = (y: number) => on.subarray(y * width, (y + 1) * width).includes(1);
	const all = Array.from({ length: height }, (_, y) => y).filter(has);
	return [all[0] ?? 0, all.at(-1) ?? 0];
};

/** A letter of the title's, with what goes over or under it. */
function letter(of: string): Dots & { long: number } {
	const key = `${come} ${of}`;
	const had = letters.get(key);
	if (had) return had;
	const by: Hand = { of: 'title', size: 16, times: 1 };
	const { from, mark, turned } = made(of)!;
	const out = { ...dots(from, by), long: measure(from, by) };
	const { on, width, height } = out;
	const [top, low] = rows(out);
	if (turned) {
		// On its head it hangs a little lower, as it does in print.
		const was = on.slice();
		on.fill(0);
		for (let y = top; y <= low; y++) for (let x = 0; x < out.long; x++) if (was[y * width + x]) on[(top + low - y + 3) * width + (out.long - 1 - x)] = 1;
	}
	if (mark) {
		const under = mark === '\u0327';
		let head = top;
		if (from === 'i') {
			// The mark is there instead of the dot.
			head = rows(dots('n', by))[0];
			on.fill(0, 0, head * width);
		}
		const [first, last] = [0, 1].map((end) => {
			const at = Array.from({ length: width }, (_, x) => x).filter((x) => Array.from({ length: height }, (_, y) => on[y * width + x]).includes(1));
			return end ? at.at(-1)! : at[0];
		});
		const shape = MARKS[mark];
		const left = Math.max(0, Math.round((first + last + 1 - shape[0].length) / 2));
		const at = under ? low + 1 : head - 1 - shape.length;
		shape.forEach((row, y) => [...row].forEach((c, x) => c === '#' && left + x < width && (on[(at + y) * width + left + x] = 1)));
	}
	letters.set(key, out);
	return out;
}

function titled(text: string): Dots {
	const all = [...text].map(letter);
	const width = all.reduce((n, { long }) => n + long, 0) + 2;
	const height = OVER + UNDER;
	const on = new Uint8Array(width * height);
	let x = 0;
	for (const l of all) {
		for (let y = 0; y < height; y++) for (let i = 0; i < l.width && x + i < width; i++) if (l.on[y * l.width + i]) on[y * width + x + i] = 1;
		x += l.long;
	}
	return { width, height, foot: OVER, on };
}

/** How wide a text is, in pixels. */
export function long(text: string, size: number): number {
	const by = hand(text, size);
	return (by.of === 'title' ? [...plain(text)].reduce((n, c) => n + letter(c).long, 0) : measure(text, by)) * by.times;
}

/** A text dot by dot, in pixels of the picture. */
export function write(text: string, size: number): Dots {
	const by = hand(text, size);
	const of = by.of === 'title' ? titled(plain(text)) : dots(text, by);
	const { times } = by;
	if (times === 1) return of;
	const [width, height] = [of.width * times, of.height * times];
	return { width, height, foot: of.foot * times, on: Uint8Array.from({ length: width * height }, (_, i) => of.on[Math.floor(i / width / times) * of.width + Math.floor((i % width) / times)]) };
}
