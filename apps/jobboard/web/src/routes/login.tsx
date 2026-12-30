import { useEffect, useState } from 'react';
import { KbveUsernameSetup } from '@kbve/astro/components/user/KbveUsernameSetup';
import { LoginForm } from '../components/LoginForm';
import { useKbveSession } from '../lib/auth';
import {
	KBVE_API_URL,
	accessToken,
	refreshClaims,
	signOut,
} from '../lib/session';

function UsernameSetup() {
	const [token, setToken] = useState<string | null>(null);
	useEffect(() => {
		let live = true;
		void accessToken().then((t) => live && setToken(t));
		return () => {
			live = false;
		};
	}, []);
	if (!token) return null;
	return (
		<div>
			<KbveUsernameSetup
				accessToken={token}
				apiBaseUrl={KBVE_API_URL}
				onComplete={() => void refreshClaims(true)}
			/>
			<button
				type="button"
				onClick={() => void signOut()}
				className="mt-2 w-full text-center text-sm text-zinc-400 transition hover:text-zinc-200">
				Sign out
			</button>
		</div>
	);
}

/** The sign-in form, or the username step for a new account. */
export function LoginPanel() {
	const { needsUsername } = useKbveSession();
	return needsUsername ? <UsernameSetup /> : <LoginForm />;
}
