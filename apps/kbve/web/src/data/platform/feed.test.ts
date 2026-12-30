import { describe, expect, it } from 'vitest';
import { PinSourceCodes, type PlatformPin } from '@kbve/proto/platform-schema';
import {
	changesFrom,
	cycleOf,
	KEEP_CHANGES,
	readDocsFreshness,
	readPlatformFeed,
	supportFrom,
	versionIn,
} from './feed';
import { findRepoRoot, readPlatformPins } from './pins';
import { applicationSource, isStale } from './freshness';
import { liveFrom } from './live';

describe('changesFrom', () => {
	it('keeps only moves, newest first, and marks the introduction', () => {
		expect(
			changesFrom([
				{ date: '2026-09-01', version: undefined },
				{ date: '2026-09-16', version: '1.19.4' },
				{ date: '2026-10-01', version: '1.19.4' },
				{ date: '2026-10-06', version: '1.20.2' },
			]),
		).toEqual([
			{ date: '2026-10-06', from_version: '1.19.4', to_version: '1.20.2' },
			{ date: '2026-09-16', from_version: undefined, to_version: '1.19.4' },
		]);
	});

	it(`keeps the newest ${KEEP_CHANGES}`, () => {
		const revisions = Array.from({ length: 9 }, (_, i) => ({
			date: `2026-10-0${i + 1}`,
			version: `1.${i}.0`,
		}));
		const changes = changesFrom(revisions);
		expect(changes).toHaveLength(KEEP_CHANGES);
		expect(changes[0].to_version).toBe('1.8.0');
	});
});

describe('supportFrom', () => {
	const releases = [
		{ name: '1.21', eolFrom: null, latest: { name: '1.21.0' } },
		{ name: '1.20', eolFrom: '2027-04-01', latest: { name: '1.20.5' } },
	];

	it('reads the line the pin is on, prefix and suffix aside', () => {
		expect(supportFrom('cilium', 'v1.20.4-thick', releases)).toEqual({
			cycle: '1.20',
			eol: '2027-04-01',
			latest_in_cycle: '1.20.5',
			latest_cycle: '1.21',
			source: 'https://endoflife.date/cilium',
		});
	});

	it('says nothing for a line upstream does not list', () => {
		expect(supportFrom('cilium', '1.17.0', releases)).toBeUndefined();
		expect(cycleOf('snapshot-thick')).toBeUndefined();
	});
});

describe('versionIn', () => {
	const chart: PlatformPin = {
		id: 'gitlab-runner-runners',
		name: 'gitlab-runner (runners)',
		version: '0.94.2',
		source: PinSourceCodes.PIN_SOURCE_HELM_CHART,
		pinned_in: 'kube/gitlab/runners/application.yaml',
		chart: 'gitlab-runner',
	};

	it('finds a renamed duplicate by its chart in an older copy', () => {
		const old = [
			'kind: Application',
			'metadata:',
			'    name: gitlab-runner',
			'spec:',
			'    source:',
			'        chart: gitlab-runner',
			'        targetRevision: 0.92.1',
		].join('\n');
		expect(versionIn(old, chart)).toBe('0.92.1');
	});

	it('reads a build arg', () => {
		const pin = readPlatformPins().pins!.find((p) => p.id === 'firecracker')!;
		expect(versionIn('FROM x\nARG FC_VERSION=1.16.2\n', pin)).toBe('1.16.2');
	});
});

describe('committed feeds', () => {
	const root = findRepoRoot();

	it('parse against the platform contract and cover the tree', () => {
		const feed = readPlatformFeed(root);
		const docs = readDocsFreshness(root);
		expect(feed?.pins?.length).toBeGreaterThan(10);
		expect(
			docs?.pages?.some((p) => p.path === 'docs/application/kubernetes.mdx'),
		).toBe(true);
	});
});

describe('freshness', () => {
	it('maps an application page to its source', () => {
		expect(applicationSource('/application/kubernetes/')).toBe(
			'docs/application/kubernetes.mdx',
		);
		expect(applicationSource('/project/x/')).toBeUndefined();
	});

	it('calls a page stale past sixty days', () => {
		const now = new Date('2026-11-18');
		expect(isStale('2026-09-17', now)).toBe(true);
		expect(isStale('2026-10-01', now)).toBe(false);
	});
});

describe('liveFrom', () => {
	it('reads sync and health, and keeps an unknown state as Unknown', () => {
		const live = liveFrom({
			items: [
				{
					metadata: { name: 'cilium' },
					status: { sync: { status: 'Synced' }, health: { status: 'Healthy' } },
				},
				{ metadata: { name: 'odd' }, status: { sync: { status: 'Weird' } } },
			],
		});
		expect(live.get('cilium')).toEqual({ sync: 'Synced', health: 'Healthy' });
		expect(live.get('odd')).toEqual({ sync: 'Unknown', health: 'Unknown' });
	});
});
