export interface PlayerStats {
	hp: number;
	maxHp: number;
	level?: number;
	xp?: number;
	xpNext?: number;
	attack?: number;
	kills?: number;
	mp: number;
	maxMp: number;
	ep: number;
	maxEp: number;
	username: string;
}

export type EquipmentSlot =
	| 'head'
	| 'chest'
	| 'legs'
	| 'feet'
	| 'mainHand'
	| 'offHand'
	| 'ring'
	| 'amulet';

export interface PlayerInventory {
	backpack: string[];
	equipment: Record<EquipmentSlot, string | null>;
}

export type ItemRarity =
	| 'common'
	| 'uncommon'
	| 'rare'
	| 'very_rare'
	| 'epic'
	| 'legendary'
	| 'mythic';

export interface ItemData {
	id: string;
	name: string;
	type: 'weapon' | 'armor' | 'consumable' | 'material' | 'quest';
	img: string;
	/** Sprite-atlas slot (== itemdb `key`); frame index into itemdb-atlas.png. */
	key: number;
	description: string;
	bonuses: Record<string, number>;
	durability: number;
	weight: number;
	actions: ItemAction[];
	rarity: ItemRarity;
	lore?: string;
}

export type ItemAction = 'use' | 'equip' | 'drop' | 'inspect';

export interface NPCData {
	id: string;
	name: string;
	avatar: string;
	slug: string;
	actions: NPCAction[];
}

export type NPCAction = 'talk' | 'trade' | 'steal' | 'inspect';

export interface DialogueNode {
	id: string;
	title: string;
	message: string;
	playerResponse?: string;
	backgroundImage?: string;
	options?: DialogueOption[];
}

export interface DialogueOption {
	id: string;
	title: string;
	nextDialogueId: string;
}

export interface NotificationItem {
	id: number;
	title: string;
	message: string;
	type: 'info' | 'success' | 'danger' | 'warning';
	timestamp: number;
}

export interface NPCInteractionState {
	npcId: string;
	npcName: string;
	actions: NPCAction[];
	coords: { x: number; y: number };
	eid?: number;
}

export interface TradeShopItem {
	ref: string;
	name: string;
	buyPrice: number;
}

export interface TradeModalState {
	npcId: string;
	npcName: string;
	npcEid: number;
	shopItems: TradeShopItem[];
}

export interface DialogueState {
	npcId: string;
	npcName: string;
	npcAvatar: string;
	dialogue: DialogueNode;
}

export interface DiceRollState {
	npcId: string;
	npcName: string;
	diceCount: number;
	diceValues: number[];
	totalRoll: number | null;
	phase: 'rolling' | 'result';
}

export interface ModalState {
	message: string;
	characterName?: string;
	characterImage?: string;
	backgroundImage?: string;
}
