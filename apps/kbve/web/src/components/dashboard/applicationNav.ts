import type {
	BreadcrumbCrumb,
	DashboardNavGroup,
	DashboardNavItem,
} from './dashboardNav';
import { buildBreadcrumbIn, isActiveIn } from './dashboardNav';

export const APPLICATION_ROOT: DashboardNavItem = {
	label: 'Applications',
	href: '/application/',
};

export const APPLICATION_NAV: DashboardNavGroup[] = [
	{
		label: 'Infrastructure & DevOps',
		eyebrow: 'Run the platform',
		href: '/application/#infrastructure',
		icon: 'server',
		items: [
			{
				label: 'Linux',
				href: '/application/linux/',
				copy: 'The bedrock OS — shell, systemd, permissions, and server hardening.',
			},
			{
				label: 'Docker',
				href: '/application/docker/',
				copy: 'Containers, images, Compose, and multi-stage builds for every KBVE service.',
			},
			{
				label: 'Kubernetes',
				href: '/application/kubernetes/',
				copy: 'Cluster orchestration — workloads, networking, and operators in production.',
			},
			{
				label: 'ArgoCD',
				href: '/application/argocd/',
				copy: 'GitOps continuous delivery — app-of-apps, sync waves, and drift control.',
			},
			{
				label: 'Ansible',
				href: '/application/ansible/',
				copy: 'Agentless configuration management with playbooks and inventories.',
			},
			{
				label: 'Terraform',
				href: '/application/terraform/',
				copy: 'Infrastructure as code — providers, state, and reproducible environments.',
			},
			{
				label: 'NGINX',
				href: '/application/nginx/',
				copy: 'Web serving, reverse proxying, and load balancing configuration.',
			},
			{
				label: 'Traefik',
				href: '/application/traefik/',
				copy: 'Cloud-native edge router with automatic service discovery and TLS.',
			},
			{
				label: 'Portainer',
				href: '/application/portainer/',
				copy: 'Container management UI for Docker and Kubernetes environments.',
			},
			{
				label: 'Nomad',
				href: '/application/nomad/',
				copy: 'HashiCorp workload orchestrator for containers, VMs, and binaries.',
			},
			{
				label: 'Longhorn',
				href: '/application/longhorn/',
				copy: 'Distributed block storage for Kubernetes — volumes, backups, replicas.',
			},
			{
				label: 'Proxmox',
				href: '/application/proxmox/',
				copy: 'Open-source virtualization platform for VMs and LXC containers.',
			},
			{
				label: 'Talos on Intel NUC',
				href: '/application/intel-nuc-talos/',
				copy: 'Immutable Talos Linux Kubernetes nodes on small-form-factor hardware.',
			},
			{
				label: 'Google Cloud',
				href: '/application/gcloud/',
				copy: 'GCP services, gcloud CLI, and cloud infrastructure recipes.',
			},
			{
				label: 'WireGuard',
				href: '/application/wireguard/',
				copy: 'Fast modern VPN tunnels — the mesh that links the KBVE fleet.',
			},
			{
				label: 'v01d',
				href: '/application/v01d/',
				copy: 'VOID operator daemon — virtualization, nested machines, and automation.',
			},
		],
	},
	{
		label: 'Languages & Frameworks',
		eyebrow: 'Write the code',
		href: '/application/#languages',
		icon: 'code',
		items: [
			{
				label: 'JavaScript',
				href: '/application/javascript/',
				copy: 'The web platform language — from DOM fundamentals to modern tooling.',
			},
			{
				label: 'Python',
				href: '/application/python/',
				copy: 'Scripting, automation, data work, and backend services.',
			},
			{
				label: 'Rust',
				href: '/application/rust/',
				copy: 'Memory-safe systems programming — the language behind KBVE backends.',
			},
			{
				label: 'PHP',
				href: '/application/php/',
				copy: 'Server-side scripting for the classic web stack.',
			},
			{
				label: 'CSS',
				href: '/application/css/',
				copy: 'Layout, styling, and design systems — grid, flexbox, and beyond.',
			},
			{
				label: 'Flutter',
				href: '/application/flutter/',
				copy: 'Dart-powered cross-platform UI for mobile and desktop.',
			},
		],
	},
	{
		label: 'Data & Backends',
		eyebrow: 'Store the state',
		href: '/application/#data',
		icon: 'database',
		items: [
			{
				label: 'SQL',
				href: '/application/sql/',
				copy: 'Relational fundamentals — queries, joins, indexes, and schema design.',
			},
			{
				label: 'Redis',
				href: '/application/redis/',
				copy: 'In-memory data structures for caching, queues, and pub/sub.',
			},
			{
				label: 'Supabase',
				href: '/application/supabase/',
				copy: 'Postgres platform — auth, storage, realtime, and edge functions.',
			},
			{
				label: 'PocketBase',
				href: '/application/pocketbase/',
				copy: 'Single-binary backend with embedded database and auth.',
			},
			{
				label: 'Appwrite',
				href: '/application/appwrite/',
				copy: 'Self-hosted backend-as-a-service for web and mobile apps.',
			},
			{
				label: 'Cube.js',
				href: '/application/cubejs/',
				copy: 'Semantic layer for analytics — metrics APIs over your data.',
			},
		],
	},
	{
		label: 'Game Dev & Creative',
		eyebrow: 'Ship the fun',
		href: '/application/#gamedev',
		icon: 'gamepad',
		items: [
			{
				label: 'Unity',
				href: '/application/unity/',
				copy: 'C# game engine — DOTS, Burst, and the stack behind Rareicon.',
			},
			{
				label: 'Unreal Engine',
				href: '/application/unreal/',
				copy: 'UE5 development — C++, plugins, and the KBVE Unreal toolchain.',
			},
			{
				label: 'Godot',
				href: '/application/godot/',
				copy: 'Open-source game engine with GDScript and C# workflows.',
			},
			{
				label: 'Blender',
				href: '/application/blender/',
				copy: '3D modeling, sprite baking, and asset pipelines.',
			},
			{
				label: 'OBS',
				href: '/application/obs/',
				copy: 'Open Broadcaster Software for streaming and recording.',
			},
		],
	},
	{
		label: 'Tooling & Security',
		eyebrow: 'Sharpen the workflow',
		href: '/application/#tooling',
		icon: 'shield',
		items: [
			{
				label: 'Git',
				href: '/application/git/',
				copy: 'Version control mastery — branching, LFS, worktrees, and recovery.',
			},
			{
				label: 'n8n',
				href: '/application/n8n/',
				copy: 'Workflow automation — nodes, triggers, and self-hosted pipelines.',
			},
			{
				label: 'Windmill',
				href: '/application/windmill/',
				copy: 'Code-first workflow automation — scripts as APIs, crons, and our /wm Discord jobs.',
			},
			{
				label: 'Machine Learning',
				href: '/application/ml/',
				copy: 'Models, training pipelines, and applied AI notes.',
			},
			{
				label: 'Nmap',
				href: '/application/nmap/',
				copy: 'Network discovery and security auditing from the terminal.',
			},
			{
				label: 'Authelia',
				href: '/application/authelia/',
				copy: 'Self-hosted SSO and two-factor portal for reverse proxies.',
			},
			{
				label: 'Android',
				href: '/application/android/',
				copy: 'Platform notes, ADB workflows, and device tooling.',
			},
			{
				label: 'iOS',
				href: '/application/ios/',
				copy: 'Apple platform development, signing, and deployment.',
			},
			{
				label: 'Flipper Zero',
				href: '/application/flipperzero/',
				copy: 'Portable multi-tool for pentesting and hardware exploration.',
			},
		],
	},
];

export const isApplicationActive = (pathname: string, href: string): boolean =>
	isActiveIn(APPLICATION_ROOT.href, pathname, href);

export const buildApplicationBreadcrumb = (
	pathname: string,
): BreadcrumbCrumb[] =>
	buildBreadcrumbIn(APPLICATION_NAV, APPLICATION_ROOT, pathname);
