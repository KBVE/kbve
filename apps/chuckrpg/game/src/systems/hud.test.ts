import { expect, it } from 'vitest';
import { words } from '../words';
import { unread } from './hud';

it('that the server does not answer is no longer told once it does, and all else is until it was read', () => {
	const [gone, found] = [words('news.only_here'), words('news.no_arrows')];
	const news = [gone, found].map((text) => ({ text, left: 3 }));
	expect(unread(news, 0, false)).toEqual(news);
	expect(unread(news, 0, true)).toEqual([{ text: found, left: 3 }]);
	expect(unread(news, 1, false).map((n) => n.left)).toEqual([2, 2]);
	expect(unread(news, 3, false)).toEqual([]);
});
