export { LaserEventBus, laserEvents } from './lib/core/events';
export type { LaserEventRecord } from './lib/core/events';
export {
	invariant,
	resetInvariants,
	setInvariantThrottle,
	INVARIANT_EVENT,
} from './lib/core/invariant';
export type { InvariantViolation } from './lib/core/invariant';
export type {
	LaserGameConfig,
	GameStatus,
	LaserEventMap,
	Point2D,
	Bounds2D,
	Bounds,
	Range,
	GridDirection,
	CharacterEventData,
	NotificationEventData,
} from './lib/core/types';

export { Quadtree } from './lib/spatial/quadtree';

export { findTilePath } from './lib/tile/path';
export type { TileXY } from './lib/tile/path';

export {
	isWebGLAvailable,
	installWebGLContextGuard,
	reportWebGLEvent,
} from './lib/webgl/context-guard';
export type {
	WebGLEventKind,
	ContextGuardHandlers,
} from './lib/webgl/context-guard';

export * from './lib/ecs/bitecs';

export {
	SideMap,
	nearestInRange,
	queryInRange,
	packTile,
	type PositionLike,
} from './lib/ecs/helpers';

export * from './lib/ecs/components';
export {
	EntityStore,
	Cat,
	type EntityCat,
	type SpawnData,
	type UpdateData,
} from './lib/ecs/store';

export { Domain, mix32, mulberry32, stream, rollPct } from './lib/determ';
export {
	heightAt,
	makeHeightSampler,
	riverMask,
	makeRiverSampler,
	seedFromWorld,
	HEIGHT_AMPLITUDE,
	RIVER_WIDTH_TILES,
	type HeightSampler,
	type RiverSampler,
} from './lib/determ/heightfield';

export {
	AttackShape,
	MELEE_RANGE,
	BOW_RANGE,
	inRangeAdjacent,
	lineCast,
	aoeTiles,
} from './lib/combat';

export { ReconnectingSocket, defaultCloseReason } from './lib/net/connection';
export type {
	ConnectionStatus,
	ConnectionState,
	ReconnectingSocketOptions,
	ReconnectingSocketHandlers,
} from './lib/net/connection';

export { GameClient } from './lib/net/game-client';
export { RealmChatClient } from './lib/net/realm-chat-client';
export type {
	RealmChatOptions,
	RealmChatMessage,
	RealmChatEventMap,
	RealmChatStatus,
	RealmChatState,
} from './lib/net/realm-chat-client';
export type {
	GameClientOptions,
	GameClientEventMap,
} from './lib/net/game-client';
export {
	PROTOCOL_VERSION,
	OWNER_NONE,
	ACTION_ATTACK,
	ACTION_PICKUP,
	ACTION_SHOOT,
	ACTION_LOOT,
	EPHEMERAL_INVENTORY,
	EPHEMERAL_COMBAT,
	EPHEMERAL_PROJECTILE,
	EPHEMERAL_FLOOR,
	EPHEMERAL_PICKUP,
	EPHEMERAL_ITEM_USED,
	EPHEMERAL_EQUIPPED,
	EPHEMERAL_STATS,
	EPHEMERAL_STATUS,
	EPHEMERAL_TRADE,
	EPHEMERAL_SHOP,
	EPHEMERAL_BLACKJACK,
	EPHEMERAL_DUEL_PROMPT,
	EPHEMERAL_PET_LEARN,
	PET_LEARN_OFFER,
	PET_LEARN_LEARNED,
	PET_LEARN_DECLINED,
	PET_LEARN_EXPIRED,
	DUEL_PROMPT_OFFER,
	DUEL_PROMPT_DECLINED,
	DUEL_PROMPT_EXPIRED,
	DUEL_PROMPT_ACCEPTED,
	DUEL_PROMPT_SENT,
	PB_USED,
	PB_DAMAGE,
	PB_MISS,
	PB_FAINT,
	PB_SWAP,
	PB_STATUS,
	PB_STATUS_DMG,
	PB_HEAL,
	PB_STAT,
	PB_NOPP,
	PB_PARALYZED,
	PB_TURN,
	PB_INFO,
	ELEMENT_NAMES,
	GENE_STATS,
	IV_MAX,
	IV_TOTAL_MAX,
	NATURE_STATS,
	NATURE_COUNT,
	FRIENDSHIP_DEVOTED,
	natureEffect,
	genderGlyph,
	PB_USED_CATEGORY_MASK,
	PB_USED_RANGED,
	PET_ACT_MOVE,
	PET_ACT_SWAP,
	PET_ACT_ITEM,
	PET_ACT_RUN,
	PET_ACT_CATCH,
	KIND_CAT_PLAYER,
	KIND_CAT_NPC,
	KIND_CAT_ITEM,
	joinFrame,
	inputFrame,
	decodeEphemeralPayload,
	decodeCard,
	bjShoeOrder,
	verifyBlackjackCommitment,
} from './lib/net/protocol';
export type {
	Dir,
	Facing,
	Tile,
	Input,
	ClientMessage,
	ServerEvent,
	Snapshot,
	EntityDelta,
	StatusKind,
	StatusView,
	PlayerView,
	Welcome,
	JoinMatch,
	ClientFrame,
	KindEntry,
	Ephemeral,
	InventoryItem,
	InventorySync,
	CorpseContents,
	PetBattler,
	PetBattleWireEvent,
	PetBattleReplay,
	PetMoveOption,
	PetBattleState,
	PetMoveView,
	PetView,
	PetRosterSync,
	PetNotice,
	PetLearnOffer,
	DuelPrompt,
	ShopResult,
	CombatEvent,
	ProjectileEvent,
	FloorChangeEvent,
	PickupEvent,
	ItemUsedEvent,
	ItemPlacedEvent,
	EquippedEvent,
	StatsEvent,
	StatusEvent,
	BjActionKind,
	BlackjackHandView,
	BlackjackSeatView,
	BlackjackStateView,
	CardSuit,
	CardRank,
	DecodedCard,
} from './lib/net/protocol';

export {
	usernameFromToken,
	createNetConfig,
	makeWsResolver,
	createChatClient,
} from './lib/auth/game-auth';
export type {
	GameSession,
	SessionSource,
	GameNetConfig,
	NetConfigOptions,
	GameNetConfigStore,
	ChatConfig,
} from './lib/auth/game-auth';

export {
	setExternalOpener,
	getExternalOpener,
	openExternal,
	onExternalClick,
} from './lib/embed/external';
export type { ExternalOpener } from './lib/embed/external';
export {
	installDiscordExternal,
	encourageHardwareAcceleration,
} from './lib/embed/discord-external';
export type { DiscordExternalSdk } from './lib/embed/discord-external';

export { AdCard } from './lib/promo/PromoCard';
export type { AdCardProps } from './lib/promo/PromoCard';
export { pickAd, AdRegistry, laserAds } from './lib/promo/registry';
export type { AdCreative } from './lib/promo/types';

export {
	I18nStore,
	laserI18n,
	I18nProvider,
	useTranslation,
	type LocaleMessages,
	type I18nVars,
	type I18nOptions,
	type UseTranslation,
} from './lib/i18n';
