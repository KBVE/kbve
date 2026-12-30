import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { byPackage, noticeKind, notices, securityView, vulnerabilities, warnings } from './securityView';

const feed = {
	generated_at: '2026-11-19T16:12:21Z',
	summary: { critical: 0, high: 1, medium: 2, low: 0, info: 1 },
	ecosystems: {
		npm: {
			total: 3,
			severities: { high: 1, medium: 2 },
			advisories: [
				{ id: '2', title: 'b', severity: 'medium', package: 'seroval', url: 'u' },
				{ id: '1', title: 'a', severity: 'high', package: 'zod', url: 'u' },
				{ id: '2', title: 'b', severity: 'medium', package: 'seroval', url: 'u' },
				{ id: '9', title: 'x', severity: 'bogus', package: 'nope' },
			],
		},
		cargo: {
			total: 1,
			severities: { info: 1 },
			advisories: [{ id: 'RUSTSEC-1', title: 'paste is unmaintained', severity: 'info', package: 'paste', url: null }],
		},
	},
};

describe('securityView', () => {
	it('lists each advisory once per package, worst first', () => {
		const v = securityView(feed)!;
		const npm = v.groups.find((g) => g.eco === 'npm')!;
		expect(npm.advisories.map((a) => a.package)).toEqual(['zod', 'seroval']);
		expect(v.urgent).toBe(1);
	});

	it('keeps unmaintained and unsound notices apart from vulnerabilities', () => {
		const cargo = securityView(feed)!.groups.find((g) => g.eco === 'cargo')!;
		expect(vulnerabilities(cargo)).toEqual([]);
		expect(warnings(cargo).map((a) => a.package)).toEqual(['paste']);
		expect(cargo.severities.info).toBe(1);
	});

	it('refuses a feed with no ecosystems', () => {
		expect(securityView({ summary: {} })).toBeNull();
		expect(securityView(null)).toBeNull();
	});

	it('reads the published feed whole', () => {
		const raw = JSON.parse(readFileSync('public/data/dashboard/security.json', 'utf8'));
		const v = securityView(raw)!;
		expect(v.summary).toEqual(raw.summary);
		for (const g of v.groups) {
			const rows: { id: string; package: string }[] = raw.ecosystems[g.eco].advisories;
			expect(g.total).toBe(rows.length);
			expect(g.advisories.length).toBe(new Set(rows.map((r) => `${r.id} ${r.package}`)).size);
		}
	});

	it('has no count for what the feed left out', () => {
		const v = securityView({ ...feed, summary: { high: 1 } })!;
		expect(v.summary).toEqual({ critical: null, high: 1, medium: null, low: null, info: null });
		expect(v.urgent).toBeNull();
		expect(v.groups[0]!.severities.critical).toBeNull();
	});

	it('groups a package\'s advisories into one fix, worst first, with versions and fixes', () => {
		const v = securityView({
			...feed,
			ecosystems: {
				cargo: {
					advisories: [
						{ id: 'A', title: 'a', severity: 'medium', package: 'webpki', url: '', version: '0.101.1', fix: '>=0.103.10' },
						{ id: 'A', title: 'a', severity: 'medium', package: 'webpki', url: '', version: '0.102.8', fix: '>=0.103.10' },
						{ id: 'B', title: 'b', severity: 'low', package: 'webpki', url: '', version: '0.101.1' },
						{ id: 'C', title: 'c', severity: 'high', package: 'h2', url: '', version: '0.4.1' },
					],
				},
			},
		})!;
		const g = byPackage(vulnerabilities(v.groups[0]!));
		expect(g.map((p) => p.package)).toEqual(['h2', 'webpki']);
		expect(g[1]).toMatchObject({ worst: 'medium', versions: ['0.101.1', '0.102.8'], fixes: ['>=0.103.10'] });
		expect(g[1]!.advisories).toHaveLength(2);
	});

	it('sorts notices by kind, reading old feeds by id and title', () => {
		const n = (id: string, title: string, kind = '') => ({ id, title, kind, severity: 'info' as const, package: id, url: '', versions: [], fix: '' });
		expect(noticeKind(n('yanked:x@1', 'x 1 is yanked'))).toBe('yanked');
		expect(noticeKind(n('R1', '`paste` is unmaintained'))).toBe('unmaintained');
		expect(noticeKind(n('R2', 'whatever', 'unsound'))).toBe('unsound');
		expect(noticeKind(n('R3', 'Arrow reads out of bounds'))).toBe('informational');
		const v = securityView(feed)!;
		expect(notices(v.groups).unmaintained.map((a) => a.package)).toEqual(['paste']);
		const twice = securityView({
			...feed,
			ecosystems: { cargo: { advisories: [n('R4', 'x'), n('R5', 'y')].map((a) => ({ ...a, package: 'heapless' })) } },
		})!;
		expect(notices(twice.groups).informational).toHaveLength(1);
	});
});
