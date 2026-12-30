export { AuthBridge } from './AuthBridge';
export {
	PROVIDERS,
	isOAuthProvider,
	type OAuthProvider,
} from './providers';
export { useAuthBridge } from './useAuthBridge';
export { bootAuth, resolveStaffFlag } from './bootAuth';
export { IDBStorage } from './IDBStorage';
export {
	setSharedToken,
	getSharedToken,
	clearSharedToken,
} from './cross-domain';
export {
	registerSupabaseGateway,
	getSupabaseGateway,
	getAccessToken,
} from './registry';
export { useSession, type SessionView } from './useSession';
export {
	LoginButtons,
	ALL_PROVIDERS,
	type LoginButtonsProps,
	type LoginButtonClasses,
} from './LoginButtons';
