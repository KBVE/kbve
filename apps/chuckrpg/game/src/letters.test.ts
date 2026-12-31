import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { hand, made } from './letters';

const locales = join(import.meta.dirname, '../../../../schemas/i18n/locales');
const all = (of: object): string[] => Object.values(of).flatMap((v) => (typeof v === 'string' ? [v] : all(v)));
const said = (l: string) => all(JSON.parse(readFileSync(join(locales, l, 'game.chuckrpg.json'), 'utf8')));

describe('the letters of the titles', () => {
	it('are made with their marks, or stood on their heads', () => {
		expect(made('ñ')).toEqual({ from: 'n', mark: '\u0303' });
		expect(made('Ç')).toEqual({ from: 'C', mark: '\u0327' });
		expect(made('¿')).toEqual({ from: '?', turned: true });
		expect([made('あ'), made('Я'), made('ø')]).toEqual([null, null, null]);
	});

	it('write all that is said in the languages of the west', () => {
		expect(readdirSync(locales)).toContain('es');
		for (const l of ['en', 'es', 'pt']) for (const text of said(l)) if (!/·/.test(text)) expect(hand(text, 15).of, `${l}: ${text}`).toBe('title');
	});

	it('are drawn at their own size or whole times it, and give way to others for what they have not', () => {
		expect([14, 22, 52].map((size) => hand('Iron Sword', size))).toEqual([1, 2, 3].map((times) => ({ of: 'title', size: 16, times })));
		expect(hand('Iron Sword', 12)).toEqual({ of: 'small', size: 12, times: 1 });
		expect(hand('Iron Sword', 10).size).toBe(10);
		expect(hand('鉄の剣', 15).of).toBe('small');
		expect([hand('लोहे की तलवार', 15).of, hand('लोहे की तलवार', 12).of, hand('Мария: नमस्ते', 15).of]).toEqual(['hindi', 'small', 'small']);
		expect(['में', 'हिंसा', 'कों', 'कंकाल', 'हूँ'].map((text) => hand(text, 15).of)).toEqual(['small', 'small', 'small', 'hindi', 'hindi']);
	});
});
