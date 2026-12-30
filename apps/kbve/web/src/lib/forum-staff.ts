import type { StaffCheck } from '@kbve/proto/profile-schema';
import { viewingAsMember } from '@kbve/droid/state/auth';
import { cacheThenLoad } from './idb-cache';

const SHELF = { freshMs: 10 * 60_000, keepMs: 24 * 60 * 60_000 };

/**
 * Shows the moderation buttons as soon as it is known, and again if a newer
 * answer differs. The service checks every action itself.
 */
export async function onForumStaff(
	userId: string,
	accessToken: string,
	use: (isStaff: boolean) => void,
): Promise<void> {
	if (!userId || viewingAsMember()) return use(false);
	await cacheThenLoad(
		`forum:staff:${userId}`,
		SHELF,
		async () => {
			const res = await fetch('/api/v1/me/staff', {
				headers: { Authorization: `Bearer ${accessToken}` },
			});
			if (res.status === 401 || res.status === 403) return false;
			if (!res.ok) return null;
			return ((await res.json()) as StaffCheck).is_staff === true;
		},
		use,
	);
}
