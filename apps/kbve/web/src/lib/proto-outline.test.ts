import { describe, expect, it } from 'vitest';

import {
	blank,
	protoOutline,
	protoSymbols,
	resolveType,
	scopeAt,
} from './proto-outline';

const ITEM = `syntax = "proto3";
package kbve.item.v1;

import "kbve/common/v1/rarity.proto";
import public "google/protobuf/struct.proto";

// message Ghost { is only a comment }
message Item {
  string name = 1; // "a } brace in a comment"
  kbve.common.v1.Rarity rarity = 2;
  Stats stats = 3;
  message Stats {
    option (x) = { a: 1 };
    int32 hp = 1;
  }
  oneof kind {
    Weapon weapon = 4;
  }
}

enum Weapon {
  WEAPON_UNSPECIFIED = 0;
}

service Items {
  rpc Get(Item) returns (Item);
}
`;

const RARITY = `syntax = "proto3";
package kbve.common.v1;
enum Rarity { RARITY_UNSPECIFIED = 0; }
`;

describe('protoOutline', () => {
	const o = protoOutline(ITEM);

	it('reads the package and every import', () => {
		expect(o.pkg).toBe('kbve.item.v1');
		expect(o.imports).toEqual([
			{ path: 'kbve/common/v1/rarity.proto', line: 4 },
			{ path: 'google/protobuf/struct.proto', line: 5 },
		]);
	});

	it('names declarations by scope, ignoring comments and option braces', () => {
		expect(
			o.decls.map((d) => [d.kind, d.full, d.line, d.end, d.depth]),
		).toEqual([
			['message', 'kbve.item.v1.Item', 8, 19, 0],
			['message', 'kbve.item.v1.Item.Stats', 12, 15, 1],
			['oneof', 'kbve.item.v1.Item.kind', 16, 18, 1],
			['enum', 'kbve.item.v1.Weapon', 21, 23, 0],
			['service', 'kbve.item.v1.Items', 25, 27, 0],
			['rpc', 'kbve.item.v1.Items.Get', 26, 26, 1],
		]);
	});

	it('scopes a line to its innermost message', () => {
		expect(scopeAt(o, 14)).toBe('kbve.item.v1.Item.Stats');
		expect(scopeAt(o, 17)).toBe('kbve.item.v1.Item');
		expect(scopeAt(o, 22)).toBe('kbve.item.v1');
	});

	it('blanks comments and strings without moving columns', () => {
		const line = ITEM.split('\n')[8];
		const bare = blank(ITEM).split('\n')[8];
		expect(bare).toHaveLength(line.length);
		expect(bare).not.toContain('}');
	});
});

describe('resolveType', () => {
	const symbols = protoSymbols([
		{ path: 'kbve/item/v1/item.proto', outline: protoOutline(ITEM) },
		{ path: 'kbve/common/v1/rarity.proto', outline: protoOutline(RARITY) },
	]);

	it('tries the innermost scope first, then each enclosing one', () => {
		expect(resolveType('Stats', 'kbve.item.v1.Item', symbols)?.line).toBe(12);
		expect(resolveType('Weapon', 'kbve.item.v1.Item', symbols)?.line).toBe(21);
		expect(resolveType('common.v1.Rarity', 'kbve.item.v1', symbols)?.path).toBe(
			'kbve/common/v1/rarity.proto',
		);
	});

	it('takes a leading dot as already full, and knows no scalars', () => {
		expect(resolveType('.kbve.common.v1.Rarity', 'x', symbols)?.kind).toBe(
			'enum',
		);
		expect(resolveType('string', 'kbve.item.v1.Item', symbols)).toBeNull();
		expect(resolveType('Stats', 'kbve.item.v1', symbols)).toBeNull();
	});
});
