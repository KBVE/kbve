import { createElement } from 'react';
import { registerView } from '../engine';
import {
	IconMic,
	IconCpu,
	IconTerminal,
	IconUser,
	IconDashboard,
	IconChat,
} from '../components/Icons';
import { AudioView } from './audio';
import { ModelsView } from './models';
import { DevOpsView } from './devops';
import { DashboardView } from './dashboard';
import { ChatView } from './chat';
import { IotView } from './iot';
import { ProfileView } from './profile';

// Register all views at import time.
// Order here determines sidebar order.
export function initViews() {
	registerView({
		id: 'devops',
		label: 'DevOps',
		icon: createElement(IconTerminal),
		component: DevOpsView,
	});
	registerView({
		id: 'dashboard',
		label: 'Dashboard',
		icon: createElement(IconDashboard),
		component: DashboardView,
	});
	registerView({
		id: 'audio',
		label: 'Audio',
		icon: createElement(IconMic),
		component: AudioView,
	});
	registerView({
		id: 'models',
		label: 'Models',
		icon: createElement(IconCpu),
		component: ModelsView,
	});
	registerView({
		id: 'chat',
		label: 'Chat',
		icon: createElement(IconChat),
		component: ChatView,
	});
	registerView({
		id: 'iot',
		label: 'IoT',
		icon: createElement(IconCpu),
		component: IotView,
	});
	registerView({
		id: 'profile',
		label: 'Profile',
		icon: createElement(IconUser),
		component: ProfileView,
		hidden: true,
	});
}
