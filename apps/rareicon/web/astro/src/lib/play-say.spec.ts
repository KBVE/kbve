import { afterEach, describe, it, expect } from 'vitest';
import { say } from './play-say';

const page = (lang: string, words: unknown) => {
	document.documentElement.lang = lang;
	const tag = document.createElement('script');
	tag.type = 'application/json';
	tag.id = 'words';
	tag.textContent = JSON.stringify(words);
	document.body.append(tag);
};

afterEach(() => {
	document.body.replaceChildren();
	document.documentElement.lang = '';
});

describe('say', () => {
	const words = {
		words: {
			en: { 'signin.sign_out': 'Sign out', 'signin.guest': 'playing as a guest' },
			xx: { 'signin.sign_out': 'Xign xout' },
		},
	};

	it('reads the page locale, English where it has none', () => {
		page('xx', words);
		expect(say('signin.sign_out')).toBe('Xign xout');
		expect(say('signin.guest')).toBe('playing as a guest');
	});

	it('falls back to the key with no words on the page', () => {
		expect(say('signin.sign_out')).toBe('signin.sign_out');
	});
});
