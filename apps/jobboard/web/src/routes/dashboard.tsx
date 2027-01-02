import { useEffect } from 'react';
import { DashboardShell } from '../layout/DashboardShell';
import { ErrorNote, Spinner } from '../components/ui';
import { useAuth } from '../lib/auth';
import { useStaffContext } from '../lib/staff';

export function DashboardPage() {
	const { signedIn, hasCapability, loading, error } = useAuth();
	const staff = useStaffContext();

	const settling = loading || (signedIn && staff.loading);
	const allowed = hasCapability || staff.isStaff;

	useEffect(() => {
		if (settling) return;
		if (!signedIn) location.assign('/login');
		else if (!allowed && !error) location.assign('/apply');
	}, [settling, signedIn, allowed, error]);

	if (!settling && signedIn && !allowed && error) {
		return (
			<div className="flex min-h-screen items-center justify-center">
				<ErrorNote error={error} />
			</div>
		);
	}

	if (settling || !signedIn || !allowed) {
		return (
			<div className="flex min-h-screen items-center justify-center">
				<Spinner label="Loading…" />
			</div>
		);
	}

	return <DashboardShell />;
}
