export {
	$auth,
	$isStaff,
	$staffAccount,
	VIEW_AS_KEY,
	viewingAsMember,
	setAuth,
	resetAuth,
	AuthFlags,
	AuthPresets,
	hasAuthFlag,
	type AuthTone,
	type AuthFlag,
	type AuthState,
} from './auth';

export { $currentPath, bootRouter } from './router';

export {
	$activeTooltip,
	$drawerOpen,
	$modalId,
	openTooltip,
	closeTooltip,
	openDrawer,
	closeDrawer,
	openModal,
	closeModal,
} from './ui';

export {
	$bentoShipment,
	$bentoLedger,
	shipBentoWord,
	advanceBentoShipment,
	resetBentoFlow,
	type BentoStage,
	type BentoShipment,
} from './bento';

export { $toasts, addToast, removeToast } from './toasts';

export { showWelcomeToast } from './welcome-toast';

export {
	syncThemeToDexie,
	broadcastThemeChange,
	observeThemeChanges,
} from './theme-sync';

export { OverlayManager } from './overlay-manager';
export type { RenderPath } from './overlay-manager';

export {
	$profileCache,
	clearProfileCache,
	fetchAndCacheProfile,
	fetchProfileFromApi,
	getProfileFromCache,
	PROFILE_CACHE_TTL_MS,
	PROFILE_DEFAULT_API_BASE,
	readProfileForFastPaint,
	readSupabaseSessionFromStorage,
	setProfileCache,
	type CachedSupabaseSession,
	type DroidProfile,
	type FetchProfileOptions,
	type ProfileCacheEnvelope,
	type ProfileFastPaintResult,
} from './profile';

export {
	$staffPermissions,
	applyStaffFlagFromCache,
	bootStaffPermissions,
	clearStaffPermsCache,
	fetchAndCacheStaffPermissions,
	fetchStaffPermissionsFromApi,
	getStaffPermsFromCache,
	setStaffPermsCache,
	STAFF_CACHE_TTL_MS,
	type FetchStaffPermsOptions,
	type StaffPermsEnvelope,
} from './staff';

export {
	broadcastProfileClear,
	broadcastProfileRefresh,
	broadcastStaffClear,
	broadcastStaffRefresh,
	installSyncBusListener,
	type SyncBusMessage,
} from './sync-bus';

export {
	disposeProfileSync,
	installProfileSync,
	refreshProfileSyncNow,
	type AuthEventLike,
	type ProfileSyncOptions,
} from './profile-sync';
