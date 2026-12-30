import { describe, expect, it } from 'vitest';
import { chatRoomMarkup } from './markup';

describe('chatRoomMarkup', () => {
	it('carries every hook mountChatRoom binds to', () => {
		const html = chatRoomMarkup('wss://example.test/ws?a=1&b="2"');
		expect(html).toContain('id="kbve-chat-root"');
		expect(html).toContain(
			'data-ws-url="wss://example.test/ws?a=1&amp;b=&quot;2&quot;"',
		);
		for (const hook of ['status', 'composer', 'signin', 'users', 'profile']) {
			expect(html).toContain(`data-chat="${hook}`);
		}
		expect(html).not.toMatch(/\{[A-Za-z]/);
	});
});
