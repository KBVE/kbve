import { describe, expect, it } from 'vitest';
import { REPLY_LIMIT_BYTES, hasQuote, replyBytes, sizeLabel, stripQuote } from './compose';

const quote = '\n\nOn 11/19/2026, 8:40:00 AM, ana@example.com wrote:\n> Doors open at eight.\n> Ana\n';

describe('compose helpers', () => {
	it('counts bytes, not characters', () => {
		expect(replyBytes('abc')).toBe(3);
		expect(replyBytes('é')).toBe(2);
		expect(replyBytes('🗝️')).toBe(7);
	});

	it('labels the size against the limit', () => {
		expect(sizeLabel(17)).toBe('17 B of 64 KB');
		expect(sizeLabel(2048)).toBe('2.0 KB of 64 KB');
		expect(sizeLabel(REPLY_LIMIT_BYTES)).toBe('64 KB of 64 KB');
	});

	it('finds and strips the trailing quote, keeping the reply', () => {
		const text = `I have the keys.${quote}`;
		expect(hasQuote(text)).toBe(true);
		expect(stripQuote(text)).toBe('I have the keys.\n');
		expect(hasQuote(quote)).toBe(true);
		expect(stripQuote(quote).trim()).toBe('');
	});

	it('leaves a quote alone once the user writes below it', () => {
		const text = `${quote}See you then.`;
		expect(hasQuote(text)).toBe(false);
		expect(stripQuote(text)).toBe(text);
	});
});
