// A story's id, made as the database's gen_ulid() makes a thread's: twelve hex
// digits of milliseconds, then twenty of chance. It becomes its thread's own id.

import { randomBytes } from 'node:crypto';

export const newUlid = (at = Date.now()) => at.toString(16).padStart(12, '0') + randomBytes(10).toString('hex');

const FIRST = Date.UTC(2026, 0, 1);
const DAY = 86_400_000;

/** Why a ulid is not one, or undefined when it is. A made-up one fails on its time. */
export function ulidProblem(id: string, now = Date.now()): string | undefined {
	if (!/^[0-9a-f]{32}$/.test(id)) return 'is not 32 lowercase hex digits';
	const at = Number.parseInt(id.slice(0, 12), 16);
	if (at < FIRST || at > now + DAY) return 'does not carry the time it was made';
	if (/^(.)\1+$/.test(id.slice(12))) return 'is not random';
	return undefined;
}
