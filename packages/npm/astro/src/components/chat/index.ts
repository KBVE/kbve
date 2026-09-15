export * from './lib/store';
export * from './lib/format';
export * from './service';
export * from './registry';

export {
	bootAuth,
	refreshAuth,
	setUsername,
	decodeJwtUsername,
	PROVIDERS,
	$authState,
	$authToken,
	$avatarUrl,
	$swReady,
	$idbReady,
	$bootError,
	$bootReady,
} from './auth';
export type { AuthState, OAuthProvider } from './auth';

// The islands are re-exported here rather than imported from
// AstroChatRoom.astro by relative path: only files the export map names get
// built, so a relative './islands/X' would ship as a .d.ts with no .js beside
// it and resolve to nothing in the published package. Local consumers resolve
// through tsconfig paths and would never have caught it.
export { ChatBootController } from './islands/ChatBootController';
export { ConnectionPill } from './islands/ConnectionPill';
export { MeAvatar } from './islands/MeAvatar';
export { ChannelPill } from './islands/ChannelPill';
export { ChannelRail } from './islands/ChannelRail';
export { ConnectionBanner } from './islands/ConnectionBanner';
export { MessageFeed } from './islands/MessageFeed';
export { ChatInput } from './islands/ChatInput';
export { UserList } from './islands/UserList';
export { AuthOverlay } from './islands/AuthOverlay';
