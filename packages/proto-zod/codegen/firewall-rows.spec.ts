import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { FirewallSnapshotSchema } from '../src/platform-schema.ts';

const snapshot = () =>
	JSON.parse(
		readFileSync(
			new URL(
				'../../../crates/kbve-proto/tests/fixtures/firewall_snapshot.json',
				import.meta.url,
			),
			'utf8',
		),
	);

describe('a firewall snapshot reads as kbve_proto::json reads it', () => {
	it('reads the fixture', () => {
		const s = FirewallSnapshotSchema.parse(snapshot());
		expect(s.version).toBe(42);
		expect(s.limits?.[0]?.steps?.map((x) => x.action)).toEqual([
			'FIREWALL_LIMIT_ACTION_THROTTLE',
			'FIREWALL_LIMIT_ACTION_KICK',
		]);
	});

	it('refuses an unknown key or enum name', () => {
		const typo = snapshot();
		typo.bans[0].surfce = 'FIREWALL_SURFACE_CHAT';
		expect(FirewallSnapshotSchema.safeParse(typo).success).toBe(false);
		const bare = snapshot();
		bare.bans[0].surface = 'GLOBAL';
		expect(FirewallSnapshotSchema.safeParse(bare).success).toBe(false);
	});

	it('refuses a staff reason or identity on a snapshot ban', () => {
		const leak = snapshot();
		leak.bans[0].created_by = '5f1c2b3a-0d4e-4f6a-8b7c-9d0e1f2a3b4d';
		expect(FirewallSnapshotSchema.safeParse(leak).success).toBe(false);
	});

	it('reads a field left out as its default, as proto3 JSON does', () => {
		const lean = snapshot();
		delete lean.bans[1].public_reason;
		delete lean.limits[3].window_secs;
		expect(FirewallSnapshotSchema.safeParse(lean).success).toBe(true);
	});
});
