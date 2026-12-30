import { describe, expect, it } from 'vitest';
import {
	clickhouseTime,
	errorFigures,
	errorsStatus,
	fetchErrorGroups,
	isNewGroup,
	triageKey,
	triageKeyOf,
	type DashGet,
} from './index';

const group = (service: string, cnt: number, first_seen: string) => ({
	pod_namespace: 'ns',
	service,
	signature: `${service} failed`,
	cnt,
	first_seen,
	last_seen: '2026-12-16 10:00:00.000',
	trend: [0, 1],
	sample: `${service}: it failed`,
});

const NOW = Date.parse('2026-12-16T10:30:00Z');

describe('fetchErrorGroups', () => {
	it('asks for the last hour and puts the busiest group first', async () => {
		let body = '';
		const get: DashGet = async (_path, init) => {
			body = String(init?.body);
			return new Response(
				JSON.stringify({
					rows: [group('a', 2, '2026-12-01 00:00:00'), group('b', 9, '2026-12-01 00:00:00')],
					count: 2,
				}),
			);
		};
		const d = await fetchErrorGroups(get);
		expect(JSON.parse(body).minutes).toBe(60);
		expect(d?.groups.map((g) => g.service)).toEqual(['b', 'a']);
	});

	it('is null on a refusal or a body that is not the schema', async () => {
		expect(await fetchErrorGroups(async () => new Response('', { status: 403 }))).toBeNull();
		expect(await fetchErrorGroups(async () => new Response('{"rows":1}'))).toBeNull();
	});
});

describe('new groups', () => {
	it('reads ClickHouse times as UTC', () => {
		expect(clickhouseTime('2026-12-16 10:00:00.000')).toBe(
			Date.parse('2026-12-16T10:00:00Z'),
		);
	});

	it('only a group first seen this hour degrades the card', () => {
		const old = group('old', 50, '2026-12-01 00:00:00');
		const fresh = group('fresh', 1, '2026-12-16 10:10:00');
		expect(isNewGroup(fresh, 60, NOW)).toBe(true);
		expect(isNewGroup(old, 60, NOW)).toBe(false);
		expect(errorsStatus({ minutes: 60, groups: [old], capped: false }, NOW)).toBe('ok');
		expect(errorsStatus({ minutes: 60, groups: [old, fresh], capped: false }, NOW)).toBe('degraded');
	});
});

describe('the Errors card', () => {
	const full = async (n: number) => {
		const rows = Array.from({ length: n }, (_, i) =>
			group(`s${i}`, 2, i ? '2026-12-01 00:00:00' : '2026-12-16 10:10:00'),
		);
		return (await fetchErrorGroups(async () => Response.json({ rows, count: n })))!;
	};

	it('gives lower bounds when the answer was cut at the kinds asked for', async () => {
		expect(errorFigures(await full(50), NOW)).toEqual([
			{ label: 'errors this hour', value: '100+' },
			{ label: 'kinds', value: '50+' },
			{ label: 'new', value: '1+' },
		]);
	});

	it('gives plain totals, zero included, for a whole answer', async () => {
		expect(errorFigures(await full(49), NOW)).toEqual([
			{ label: 'errors this hour', value: '98' },
			{ label: 'kinds', value: '49' },
			{ label: 'new', value: '1' },
		]);
		expect(errorFigures(await full(0), NOW).map((f) => f.value)).toEqual(['0', '0', '0']);
	});
});

describe('triage keys', () => {
	it('match met triage, so a row finds its issue', () => {
		expect(
			triageKey({
				pod_namespace: 'talos',
				signature: 'collecting metrics for <id>',
			}),
		).toBe('talos/18a9149f97f78855');
	});

	it('read only the marker above the sample fence', () => {
		const body =
			'<!-- metrics-fingerprint: talos/18a9149f97f78855 -->\n<!-- metrics-count: 645 -->\n\nSample:\n```text\n<!-- metrics-fingerprint: forged/0 -->\n```';
		expect(triageKeyOf(body)).toBe('talos/18a9149f97f78855');
		expect(triageKeyOf('```text\n<!-- metrics-fingerprint: forged/0 -->\n```')).toBeNull();
	});
});
