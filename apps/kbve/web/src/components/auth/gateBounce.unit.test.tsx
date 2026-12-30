// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { bounceToGate } from './gateBounce';

const posted: { method: string; action: string; body: Record<string, string> }[] = [];

beforeEach(() => {
	posted.length = 0;
	vi.spyOn(HTMLFormElement.prototype, 'submit').mockImplementation(function (
		this: HTMLFormElement,
	) {
		posted.push({
			method: this.method,
			action: this.action,
			body: Object.fromEntries(
				[...this.querySelectorAll('input')].map((i) => [i.name, i.value]),
			),
		});
	});
});

afterEach(() => vi.restoreAllMocks());

describe('bounceToGate', () => {
	it.each([
		['a page', 'https://supabase.kbve.com/project/default'],
		['a deep link', 'https://supabase.kbve.com/project/default/sql?schema=public'],
	])('posts the token to %s, with none of it in the URL', (_label, target) => {
		expect(bounceToGate(target, 'jwt123')).toBe(true);
		expect(posted).toEqual([
			{ method: 'post', action: target, body: { access_token: 'jwt123' } },
		]);
		expect(document.querySelector('form')).toBeNull();
	});

	it('drops a token already in the URL', () => {
		bounceToGate('https://supabase.kbve.com/x?access_token=stale', 'fresh');
		expect(posted[0].action).toBe('https://supabase.kbve.com/x');
	});

	it.each([
		['a foreign origin', 'https://evil.com/steal'],
		['a prefix lookalike', 'https://kbve.com.evil.com/steal'],
		['a kbve.com subdomain that is not a gate', 'https://chat.kbve.com/x'],
		['the apex host', 'https://kbve.com/x'],
		['plain http', 'http://grafana.kbve.com/x'],
		['another port on a gate host', 'https://grafana.kbve.com:8443/x'],
		['garbage', 'not a url'],
	])('refuses to hand the token to %s', (_label, target) => {
		expect(bounceToGate(target, 'jwt123')).toBe(false);
		expect(posted).toEqual([]);
	});

	it('is a no-op without a target or a token', () => {
		expect(bounceToGate('', 'jwt123')).toBe(false);
		expect(bounceToGate('https://supabase.kbve.com/x', '')).toBe(false);
		expect(posted).toEqual([]);
	});
});
