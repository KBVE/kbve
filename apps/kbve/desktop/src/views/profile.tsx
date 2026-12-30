import { useEffect } from 'react';
import { SettingsCard } from '../components/SettingsCard';
import { ThemeSwitch } from '../components/ThemeSwitch';
import { SettingsRow } from '../components/SettingsRow';
import { useAuthStore } from '../stores/auth';
import { useKbveProfileStore } from '../stores/kbveProfile';
import { ShortcutsSettings } from './shortcuts';
import { AppSettings } from './appSettings';

const muted = { color: 'var(--color-text-muted)' } as const;

function formatDate(iso: string | null | undefined): string {
	if (!iso) return 'Unknown';
	const d = new Date(iso);
	return Number.isNaN(d.getTime())
		? 'Unknown'
		: d.toLocaleDateString(undefined, {
				year: 'numeric',
				month: 'long',
				day: 'numeric',
			});
}

function providerOf(appMetadata: unknown): string | null {
	if (!appMetadata || typeof appMetadata !== 'object') return null;
	const m = appMetadata as Record<string, unknown>;
	return typeof m.provider === 'string' ? m.provider : null;
}

export function ProfileView() {
	const user = useAuthStore((s) => s.user);
	const session = useAuthStore((s) => s.session);
	const signOut = useAuthStore((s) => s.signOut);
	const kbveProfile = useKbveProfileStore((s) => s.profile);
	const kbveBalance = useKbveProfileStore((s) => s.balance);
	const kbveProfileLoading = useKbveProfileStore((s) => s.loading);
	const loadKbveProfile = useKbveProfileStore((s) => s.load);
	const loadKbveBalance = useKbveProfileStore((s) => s.loadBalance);

	const waiting = useAuthStore((s) => s.waiting);
	const unread = (otherwise: string) => (waiting ? 'Waiting…' : otherwise);
	useEffect(() => {
		if (!session) return;
		void loadKbveProfile();
		void loadKbveBalance();
	}, [session, loadKbveProfile, loadKbveBalance]);

	if (!user) {
		return (
			<div className="view-column">
				<SettingsCard title="Appearance">
					<div className="px-5 py-4">
						<ThemeSwitch />
					</div>
				</SettingsCard>
				<AppSettings />
				<SettingsCard title="Profile">
					<p className="px-5 py-4 text-caption" style={muted}>
						Not signed in.
					</p>
				</SettingsCard>
				<SettingsCard title="About">
					<div className="flex flex-col gap-2 px-5 py-4">
						<p className="text-body" style={muted}>
							KBVE Desktop — Version 0.1.0
						</p>
						<p className="text-body" style={muted}>
							MIT License
						</p>
					</div>
				</SettingsCard>
			</div>
		);
	}

	const provider = providerOf(session?.user.app_metadata);

	return (
		<div className="view-column">
			<div className="flex items-center gap-4 rounded-xl border border-(--color-border) bg-(--color-surface) p-4">
				{user.avatar_url && (
					<img
						src={user.avatar_url}
						alt=""
						className="profile-avatar rounded-full"
					/>
				)}
				<div className="flex flex-col gap-1">
					<div className="flex flex-wrap items-center gap-2">
						<span className="text-base font-semibold text-(--color-text)">
							{user.name ?? 'Account'}
						</span>
						{provider && (
							<span className="rounded-full bg-(--color-active) px-2 py-0.5 text-xs text-(--color-accent)">
								{provider}
							</span>
						)}
					</div>
					{user.email && (
						<span className="text-xs text-(--color-text-muted)">
							{user.email}
						</span>
					)}
				</div>
			</div>

			<SettingsCard title="Appearance">
				<div className="px-5 py-4">
					<ThemeSwitch />
				</div>
			</SettingsCard>

			<SettingsCard title="KBVE Profile">
				<SettingsRow label="Username" description="Your kbve.com identity">
					{kbveProfileLoading && !kbveProfile ? (
						<span className="text-caption" style={muted}>
							Loading…
						</span>
					) : kbveProfile?.username ? (
						<a
							href={`https://kbve.com/@${kbveProfile.username}`}
							target="_blank"
							rel="noreferrer"
							className="text-body">
							@{kbveProfile.username}
						</a>
					) : (
						<span className="text-caption" style={muted}>
							{kbveProfile ? 'No username claimed' : unread('Unavailable')}
						</span>
					)}
				</SettingsRow>
				<SettingsRow
					label="Connected providers"
					description="Accounts linked to your KBVE profile">
					<span className="text-caption" style={muted}>
						{kbveProfile?.connected_providers?.length
							? kbveProfile.connected_providers.join(', ')
							: kbveProfile
								? 'None'
								: unread('None')}
					</span>
				</SettingsRow>
			</SettingsCard>

			<SettingsCard title="Wallet">
				<SettingsRow
					label="Credits"
					description="Spendable balance on kbve.com">
					<span className="text-body font-mono">
						{kbveBalance ? kbveBalance.credits.toLocaleString() : unread('—')}
					</span>
				</SettingsRow>
				<SettingsRow label="Khash" description="Earned khash balance">
					<span className="text-body font-mono">
						{kbveBalance ? kbveBalance.khash.toLocaleString() : unread('—')}
					</span>
				</SettingsRow>
			</SettingsCard>

			<SettingsCard title="Account">
				<SettingsRow
					label="Member since"
					description="When this account was created">
					<span className="text-body">
						{formatDate(session?.user.created_at)}
					</span>
				</SettingsRow>
				<SettingsRow
					label="User ID"
					description="Your unique Supabase identifier">
					<span className="text-caption font-mono" style={muted}>
						{user.id}
					</span>
				</SettingsRow>
			</SettingsCard>

			<AppSettings />

			<ShortcutsSettings />

			<SettingsCard title="Session">
				<SettingsRow
					label="Sign out"
					description="End this session and return to the sign-in screen">
					<button
						type="button"
						onClick={() => void signOut()}
						className="ui-btn ui-btn--danger">
						Sign out
					</button>
				</SettingsRow>
			</SettingsCard>

			<SettingsCard title="About">
				<div className="flex flex-col gap-2 px-5 py-4">
					<p className="text-body" style={muted}>
						KBVE Desktop — Version 0.1.0
					</p>
					<p className="text-body" style={muted}>
						A cross-platform desktop application built with Tauri, React, and
						Rust.
					</p>
					<p className="text-body" style={muted}>
						MIT License
					</p>
				</div>
			</SettingsCard>
		</div>
	);
}
