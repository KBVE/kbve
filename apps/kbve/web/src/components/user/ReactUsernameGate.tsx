import { lazy, Suspense, useCallback, useEffect, useState } from 'react';
import type { Caller } from '@kbve/proto/profile-schema';
import { useSession } from '@kbve/astro/auth/useSession';
import { initSupa, getSupa } from '@/lib/supa';

// Only a signed-in user without a username ever sees the form.
const KbveUsernameSetup = lazy(() =>
	import('@kbve/astro/components/user/KbveUsernameSetup').then((m) => ({
		default: m.KbveUsernameSetup,
	})),
);

type Phase = 'checking' | 'needed' | 'hidden';

async function getToken(): Promise<string | null> {
	try {
		await initSupa();
		const result = await getSupa()
			.getSession()
			.catch(() => null);
		return result?.session?.access_token ?? null;
	} catch {
		return null;
	}
}

export default function ReactUsernameGate() {
	const { ready, authenticated } = useSession();
	const [phase, setPhase] = useState<Phase>('checking');
	const [token, setToken] = useState<string | null>(null);

	useEffect(() => {
		if (!ready) return;
		if (!authenticated) {
			setPhase('hidden');
			return;
		}
		let live = true;
		(async () => {
			const access = await getToken();
			if (!access) {
				if (live) setPhase('hidden');
				return;
			}
			try {
				const res = await fetch('/api/v1/me', {
					headers: { Authorization: `Bearer ${access}` },
				});
				if (!res.ok) {
					if (live) setPhase('hidden');
					return;
				}
				const body = (await res.json().catch(() => null)) as Caller | null;
				if (!live) return;
				if (!body) {
					setPhase('hidden');
					return;
				}
				setToken(access);
				setPhase(body.username ? 'hidden' : 'needed');
			} catch {
				if (live) setPhase('hidden');
			}
		})();
		return () => {
			live = false;
		};
	}, [ready, authenticated]);

	const onComplete = useCallback(() => {
		setPhase('hidden');
		window.location.reload();
	}, []);

	if (phase !== 'needed' || !token) return null;

	return (
		<div
			role="dialog"
			aria-modal="true"
			aria-label="Choose your username"
			style={{
				position: 'fixed',
				inset: 0,
				zIndex: 1000,
				display: 'flex',
				alignItems: 'center',
				justifyContent: 'center',
				padding: '1rem',
				background: 'rgba(0, 0, 0, 0.6)',
				backdropFilter: 'blur(4px)',
				WebkitBackdropFilter: 'blur(4px)',
			}}>
			<div style={{ width: '100%', maxWidth: '28rem' }}>
				<Suspense fallback={null}>
					<KbveUsernameSetup
						accessToken={token}
						onComplete={onComplete}
					/>
				</Suspense>
			</div>
		</div>
	);
}
