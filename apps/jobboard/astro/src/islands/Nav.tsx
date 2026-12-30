import { useEffect, useState, type ComponentType } from 'react';
import { NavView, SIGNED_OUT } from './NavView';

/** Paints signed out from HTML; the session code loads after hydration and takes over. */
export default function Nav({ pathname }: { pathname: string }) {
	const [Live, setLive] = useState<ComponentType<{ pathname: string }> | null>(
		null,
	);
	useEffect(() => {
		void import('./NavLive').then((m) => setLive(() => m.NavLive));
	}, []);
	return Live ? (
		<Live pathname={pathname} />
	) : (
		<NavView pathname={pathname} auth={SIGNED_OUT} />
	);
}
