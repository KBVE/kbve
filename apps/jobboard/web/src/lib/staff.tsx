import {
	createContext,
	useContext,
	useEffect,
	useState,
	type ReactNode,
} from 'react';
import { useSession } from '@kbve/astro/auth/useSession';
import { bootStaffPermissions } from '@kbve/droid';
import { SUPABASE_ANON_KEY, SUPABASE_URL, accessToken } from './session';

// Bits of the staff_permissions bitmask.
export const StaffPermission = {
	ADMIN: 0x4,
	DASHBOARD_MANAGE: 0x200,
	SUPERADMIN: 0x40000000,
} as const;

export interface StaffState {
	permissions: number;
	isStaff: boolean;
	loading: boolean;
	has: (bit: number) => boolean;
}

// Resolved once per session and shared, so the gate and the shell never re-run the RPC.
const StaffContext = createContext<StaffState | null>(null);

function useStaffPermissions(): StaffState {
	const { ready, authenticated, userId } = useSession();
	const [resolved, setResolved] = useState<{
		userId: string;
		bits: number;
	} | null>(null);

	useEffect(() => {
		if (!ready || !authenticated || !userId) return;
		let live = true;
		void (async () => {
			const token = await accessToken();
			if (!live) return;
			if (!token) {
				setResolved({ userId, bits: 0 });
				return;
			}
			const { cachedBitmask, refresh } = bootStaffPermissions({
				userId,
				token,
				apikey: SUPABASE_ANON_KEY,
				supabaseUrl: SUPABASE_URL,
			});
			if (cachedBitmask !== null) setResolved({ userId, bits: cachedBitmask });
			const fresh = await refresh;
			if (live && (fresh !== null || cachedBitmask === null))
				setResolved({ userId, bits: fresh ?? 0 });
		})();
		return () => {
			live = false;
		};
	}, [ready, authenticated, userId]);

	const signedIn = ready && authenticated && !!userId;
	const perms = signedIn && resolved?.userId === userId ? resolved.bits : 0;
	const isSuper = (perms & StaffPermission.SUPERADMIN) !== 0;
	return {
		permissions: perms,
		isStaff: perms > 0,
		loading: !ready || (signedIn && resolved?.userId !== userId),
		has: (bit) => isSuper || (perms & bit) !== 0,
	};
}

export function StaffProvider({ children }: { children: ReactNode }) {
	const staff = useStaffPermissions();
	return (
		<StaffContext.Provider value={staff}>{children}</StaffContext.Provider>
	);
}

export function useStaffContext(): StaffState {
	const ctx = useContext(StaffContext);
	if (!ctx) {
		throw new Error('useStaffContext must be used within StaffProvider');
	}
	return ctx;
}
