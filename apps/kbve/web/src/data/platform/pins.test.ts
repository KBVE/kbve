import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { PinSourceCodes } from '@kbve/proto/platform-schema';
import {
	applicationPins,
	coveringApplication,
	findRepoRoot,
	readPlatformPins,
	SELECTORS,
} from './pins';

describe('applicationPins', () => {
	it('reads each source of a multi-source Application', () => {
		const pins = applicationPins(
			[
				'kind: Application',
				'metadata:',
				'    name: cilium',
				'    annotations:',
				'        kbve.com/category: networking',
				'spec:',
				'    sources:',
				'        - repoURL: https://helm.cilium.io',
				'          targetRevision: 1.20.4',
				'          chart: cilium',
				'          helm:',
				'              releaseName: cilium',
				'        - repoURL: https://github.com/KBVE/kbve.git',
				'          targetRevision: main',
				'          ref: values',
			].join('\n'),
			'kube/cilium/application.yaml',
		);
		expect(pins).toEqual([
			{
				id: 'cilium',
				name: 'cilium',
				version: '1.20.4',
				source: PinSourceCodes.PIN_SOURCE_HELM_CHART,
				pinned_in: 'kube/cilium/application.yaml',
				chart: 'cilium',
				repository: 'https://helm.cilium.io',
				category: 'networking',
				application: 'cilium',
			},
		]);
	});

	it('reads a single-source Application with chart before targetRevision', () => {
		const [pin] = applicationPins(
			[
				'kind: Application',
				'metadata:',
				'    name: example',
				'spec:',
				'    source:',
				'        chart: kyverno',
				'        repoURL: https://kyverno.github.io/kyverno',
				"        targetRevision: '3.9.2'",
				'    destination:',
				'        namespace: kyverno',
			].join('\n'),
			'kube/kyverno/application.yaml',
		);
		expect(pin.version).toBe('3.9.2');
		expect(pin.repository).toBe('https://kyverno.github.io/kyverno');
	});

	it('reads an upstream git source pinned to a tag, and skips branch sources', () => {
		const pins = applicationPins(
			[
				'kind: Application',
				'metadata:',
				'    name: example',
				'spec:',
				'    sources:',
				'        - repoURL: https://github.com/kubernetes-sigs/security-profiles-operator',
				'          targetRevision: v1.1.1',
				'          path: deploy/helm',
				'        - repoURL: https://github.com/KBVE/kbve.git',
				'          targetRevision: main',
				'          ref: values',
			].join('\n'),
			'kube/security-profiles-operator/application.yaml',
		);
		expect(pins.map((p) => [p.id, p.version, p.source])).toEqual([
			[
				'security-profiles-operator',
				'v1.1.1',
				PinSourceCodes.PIN_SOURCE_GIT_TAG,
			],
		]);
	});

	it('ignores files that are not an Application', () => {
		expect(
			applicationPins('chart: x\ntargetRevision: 1.0.0', 'values.yaml'),
		).toEqual([]);
	});
});

// kube/ has not moved to this repository yet.
describe.skipIf(!existsSync(join(findRepoRoot(), 'kube')))('readPlatformPins against the tree', () => {
	const { pins = [] } = readPlatformPins();

	it('carries every selector and some charts', () => {
		const ids = new Set(pins.map((p) => p.id));
		for (const s of SELECTORS) expect(ids).toContain(s.id);
		expect(
			pins.filter((p) => p.source === PinSourceCodes.PIN_SOURCE_HELM_CHART)
				.length,
		).toBeGreaterThan(10);
		expect(ids.size).toBe(pins.length);
	});

	it('reads versions, not branches', () => {
		for (const p of pins) expect(p.version, p.id).toMatch(/^v?\d+\.\d+/);
	});
});

describe('coveringApplication', () => {
	const covers = [
		{ name: 'cnpg-operator', paths: ['kube/cnpg'] },
		{ name: 'cnpg-plugins', paths: ['kube/cnpg/plugins'] },
	];

	it('takes the Application with the longest path over the file', () => {
		expect(
			coveringApplication('kube/cnpg/plugins/barman-cloud-plugin.yaml', covers),
		).toBe('cnpg-plugins');
		expect(coveringApplication('kube/cnpg/manifests/values.yaml', covers)).toBe(
			'cnpg-operator',
		);
	});

	it('does not match a sibling that only shares a prefix', () => {
		expect(
			coveringApplication('kube/cnpg-extra/x.yaml', covers),
		).toBeUndefined();
	});
});
