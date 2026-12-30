import { MODES, type Mode } from './order';

export const FADES = [0, 4, 8, 12];

const VOLUME = 'kbve:jukebox:volume';
const FADE = 'kbve:jukebox:fade';
const ORDER = 'kbve:jukebox:order';

function read(key: string): string | null {
	try {
		return localStorage.getItem(key);
	} catch {
		return null;
	}
}

function write(key: string, v: string) {
	try {
		localStorage.setItem(key, v);
	} catch {}
}

function number(key: string, fallback: number, ok: (v: number) => boolean) {
	const raw = read(key);
	const v = raw === null ? NaN : Number(raw);
	return Number.isFinite(v) && ok(v) ? v : fallback;
}

export const storedVolume = () => number(VOLUME, 80, (v) => v > 0 && v <= 100);
export const storedFade = () => number(FADE, 8, (v) => FADES.includes(v));
export function storedMode(): Mode {
	const m = read(ORDER);
	return MODES.some((x) => x.value === m) ? (m as Mode) : 'genre';
}

export const keepVolume = (v: number) => write(VOLUME, String(v));
export const keepFade = (v: number) => write(FADE, String(v));
export const keepMode = (m: Mode) => write(ORDER, m);

const BALANCE = 'kbve:jukebox:balance';
const DUCK = 'kbve:jukebox:duck';

export const storedBalance = () =>
	number(BALANCE, 50, (v) => v >= 0 && v <= 100);
export const storedDuck = () => read(DUCK) !== '0';
export const keepBalance = (v: number) => write(BALANCE, String(v));
export const keepDuck = (on: boolean) => write(DUCK, on ? '1' : '0');
