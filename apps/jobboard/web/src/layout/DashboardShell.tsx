import { useState } from 'react';
import {
	Stack,
	PressableSurface,
	Text,
	Button,
	Avatar,
	tokens,
} from '@kbve/astro/ui';
import {
	LayoutDashboard,
	Compass,
	Briefcase,
	MessageSquare,
	User,
	Hexagon,
	Search,
	Bell,
	ShieldCheck,
	type LucideIcon,
} from 'lucide-react';
import { useBreakpoint } from './useBreakpoint';
import { StaffPermission, useStaffContext } from '../lib/staff';
import { useAuth } from '../lib/auth';
import { Overview } from './Overview';
import { StaffOverview } from './StaffOverview';
import { BrowseView } from './BrowseView';
import { JobsView } from './JobsView';
import { Profile } from './Profile';
import { VettingView } from './VettingView';
import { RightPanel, type Selection } from './RightPanel';
import { WebGpuCanvas } from '../gpu/WebGpuCanvas';
import { auroraGold } from '../gpu/auroraGold';
import { ui } from '../ui/gradients';
import type { Vertical } from '../api/client';

type Section = { id: string; label: string; Icon: LucideIcon };

// Marketplace members: browse work, manage their jobs/profile.
const MEMBER_SECTIONS: Section[] = [
	{ id: 'overview', label: 'Overview', Icon: LayoutDashboard },
	{ id: 'browse', label: 'Browse', Icon: Compass },
	{ id: 'jobs', label: 'My Jobs', Icon: Briefcase },
	{ id: 'messages', label: 'Messages', Icon: MessageSquare },
	{ id: 'profile', label: 'Profile', Icon: User },
];

// Staff: admin-oriented. Vetting only when they hold the permission for it.
const staffSections = (canVet: boolean, member: boolean): Section[] => [
	{ id: 'overview', label: 'Overview', Icon: LayoutDashboard },
	...(canVet
		? [{ id: 'vetting', label: 'Vetting', Icon: ShieldCheck } as Section]
		: []),
	...(member
		? [{ id: 'jobs', label: 'My Jobs', Icon: Briefcase } as Section]
		: []),
	{ id: 'profile', label: 'Profile', Icon: User },
];

export function DashboardShell() {
	const { user, hasCapability, signOut } = useAuth();
	const staff = useStaffContext();
	const { isDesktop, isPhone } = useBreakpoint();
	const [active, setActive] = useState<string>(() =>
		location.hash === '#jobs' && hasCapability ? 'jobs' : 'overview',
	);
	const [selection, setSelection] = useState<Selection>(null);

	const username = user?.handle ?? 'there';

	// Full role split: staff get an admin-oriented dashboard, members the
	// marketplace one. Staff with admin / dashboard-manage also get vetting.
	const isStaff = staff.isStaff;
	const canVet =
		staff.has(StaffPermission.ADMIN) ||
		staff.has(StaffPermission.DASHBOARD_MANAGE);
	const sections = isStaff ? staffSections(canVet, hasCapability) : MEMBER_SECTIONS;

	const selectVertical = (v: Vertical) =>
		setSelection({ kind: 'vertical', vertical: v });

	const main = () => {
		switch (active) {
			case 'overview':
				return isStaff ? (
					<StaffOverview
						username={username}
						canVet={canVet}
						onGoVetting={() => setActive('vetting')}
					/>
				) : (
					<Overview
						username={username}
						onGoJobs={() => setActive('jobs')}
					/>
				);
			case 'browse':
				return (
					<BrowseView
						selectedId={
							selection?.kind === 'vertical'
								? selection.vertical.id
								: undefined
						}
						onSelect={selectVertical}
					/>
				);
			case 'jobs':
				return <JobsView />;
			case 'profile':
				return <Profile />;
			case 'vetting':
				return <VettingView />;
			default:
				return (
					<Stack gap="sm">
						<Text variant="title">
							{sections.find((s) => s.id === active)?.label}
						</Text>
						<Text tone="muted">Coming soon.</Text>
					</Stack>
				);
		}
	};

	const expanded = !isPhone;

	const brand = (
		<Stack
			direction="row"
			align="center"
			gap="sm"
			style={{
				marginBottom: tokens.space.md,
				padding: `0 ${tokens.space.xs}px`,
			}}>
			<div
				style={{
					width: 40,
					height: 40,
					borderRadius: 12,
					flexShrink: 0,
					display: 'flex',
					alignItems: 'center',
					justifyContent: 'center',
					background: 'linear-gradient(135deg, #a78bfa, #e879f9)',
					boxShadow: '0 6px 18px rgba(167,139,250,0.35)',
				}}>
				<Hexagon size={20} color="#fff" />
			</div>
			{expanded ? (
				<Text
					variant="subtitle"
					weight="bold"
					style={{ color: ui.text }}>
					KBVE Jobs
				</Text>
			) : null}
		</Stack>
	);

	const rail = (
		<div style={{ padding: isPhone ? tokens.space.sm : tokens.space.md }}>
			<div
				style={{
					display: 'flex',
					flexDirection: isPhone ? 'row' : 'column',
					boxSizing: 'border-box',
					borderRadius: tokens.radius.xl,
					border: `1px solid ${ui.border}`,
					background: ui.surface,
					padding: tokens.space.sm,
					width: isPhone ? undefined : 208,
				}}>
				<Stack
					direction={isPhone ? 'row' : 'column'}
					gap="xs"
					style={{ flex: isPhone ? 1 : undefined }}>
					{expanded ? brand : null}
					{sections.map((s) => {
						const on = s.id === active;
						const color = on ? ui.purple : ui.textMuted;
						return (
							<PressableSurface
								key={s.id}
								onClick={() => setActive(s.id)}
								style={{
									flexDirection: 'row',
									alignItems: 'center',
									gap: tokens.space.sm,
									height: 44,
									padding: `0 ${expanded ? tokens.space.md : 0}px`,
									justifyContent: expanded
										? 'flex-start'
										: 'center',
									width: expanded ? undefined : 44,
									flex: isPhone ? 1 : undefined,
									borderRadius: tokens.radius.lg,
									background: on
										? 'rgba(167,139,250,0.14)'
										: 'transparent',
								}}>
								<s.Icon size={20} color={color} />
								{expanded ? (
									<Text variant="label" style={{ color }}>
										{s.label}
									</Text>
								) : null}
							</PressableSurface>
						);
					})}
				</Stack>
			</div>
		</div>
	);

	const topbar = (
		<Stack
			direction="row"
			align="center"
			gap="md"
			style={{
				padding: tokens.space.md,
				borderBottom: `1px solid ${ui.border}`,
			}}>
			<Stack
				direction="row"
				align="center"
				gap="sm"
				style={{
					flex: 1,
					maxWidth: 380,
					background: ui.surface,
					border: `1px solid ${ui.border}`,
					borderRadius: tokens.radius.pill,
					padding: `0 ${tokens.space.md}px`,
				}}>
				<Search size={16} color={ui.textFaint} />
				<input
					type="search"
					placeholder="Search jobs, people…"
					aria-label="Search jobs and people"
					className="placeholder:text-[#6b7080]"
					style={{
						flex: 1,
						minWidth: 0,
						color: ui.text,
						background: 'transparent',
						border: 0,
						outline: 'none',
						font: 'inherit',
						fontSize: 14,
						padding: `${tokens.space.sm}px 0`,
					}}
				/>
			</Stack>
			<div style={{ flex: 1 }} />
			<PressableSurface
				style={{
					width: 40,
					height: 40,
					alignItems: 'center',
					justifyContent: 'center',
					padding: 0,
					borderRadius: tokens.radius.md,
					background: ui.surface,
					border: `1px solid ${ui.border}`,
				}}
				aria-label="Notifications">
				<Bell size={18} color={ui.textMuted} />
			</PressableSurface>
			<Stack direction="row" gap="sm" align="center">
				<Avatar name={username} size={36} />
				<Button
					title="Sign out"
					variant="secondary"
					onClick={() => signOut()}
				/>
			</Stack>
		</Stack>
	);

	const rightPanel = <RightPanel selection={selection} />;

	return (
		<div style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
			<WebGpuCanvas effect={auroraGold} />
			<div
				style={{
					display: 'flex',
					flex: 1,
					minHeight: 0,
					flexDirection: isPhone ? 'column' : 'row',
					position: 'relative',
					zIndex: 1,
				}}>
				{rail}
				<div
					style={{
						display: 'flex',
						flex: 1,
						minWidth: 0,
						minHeight: 0,
						flexDirection: 'column',
					}}>
					{topbar}
					<div style={{ flex: 1, minHeight: 0, overflowY: 'auto' }}>
						<Stack gap="xl" style={{ padding: tokens.space.xl }}>
							{main()}
							{!isDesktop ? (
								<div style={{ display: 'flex', minHeight: 280 }}>
									{rightPanel}
								</div>
							) : null}
						</Stack>
					</div>
				</div>
				{isDesktop ? (
					<div
						style={{
							display: 'flex',
							flexDirection: 'column',
							boxSizing: 'border-box',
							width: 340,
							flexShrink: 0,
							borderLeft: `1px solid ${ui.border}`,
							padding: tokens.space.lg,
						}}>
						{rightPanel}
					</div>
				) : null}
			</div>
		</div>
	);
}
