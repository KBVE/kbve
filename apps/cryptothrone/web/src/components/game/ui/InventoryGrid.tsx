import { useState, useCallback } from 'react';
import { laserEvents } from '@kbve/laser';
import { getItemById } from '../data/items';
import type { ItemRarity } from '../types';
import { ItemIcon } from './ItemIcon';
import { PixelPanel } from './PixelPanel';

const RARITY_BORDER: Record<ItemRarity, string> = {
	common: 'border-stone-400/50',
	uncommon: 'border-green-400/60',
	rare: 'border-blue-400/60',
	very_rare: 'border-cyan-400/70',
	epic: 'border-purple-400/70',
	legendary: 'border-amber-400/80',
	mythic: 'border-rose-400/80',
};

interface InventoryGridProps {
	backpack: string[];
}

export function InventoryGrid({ backpack }: InventoryGridProps) {
	const [tooltipItem, setTooltipItem] = useState<{
		id: string;
		x: number;
		y: number;
	} | null>(null);

	const showTooltip = useCallback((itemId: string, e: React.MouseEvent) => {
		setTooltipItem({
			id: itemId,
			x: e.clientX + 10,
			y: e.clientY - 150,
		});
	}, []);

	const hideTooltip = useCallback(() => setTooltipItem(null), []);

	if (backpack.length === 0) {
		return <p className="text-sm text-gray-500">Empty</p>;
	}

	return (
		<div className="relative">
			<ul className="grid grid-cols-8 gap-1">
				{backpack.map((itemId, idx) => {
					const item = getItemById(itemId);
					if (!item) return null;
					return (
						<li
							key={idx}
							className="relative hover:scale-[1.3] transition ease-in-out duration-100"
							onMouseEnter={(e) => showTooltip(item.id, e)}
							onMouseLeave={hideTooltip}>
							<button
								type="button"
								aria-label={
									item.type === 'consumable'
										? `Use ${item.name}`
										: item.type === 'weapon' ||
											  item.type === 'armor'
											? `Equip ${item.name}`
											: item.name
								}
								className={
									item.type === 'consumable' ||
									item.type === 'weapon' ||
									item.type === 'armor'
										? 'cursor-pointer'
										: 'cursor-default'
								}
								onClick={() => {
									if (item.type === 'consumable') {
										laserEvents.emit('item:use', {
											ref: item.id,
										});
									} else if (
										item.type === 'weapon' ||
										item.type === 'armor'
									) {
										laserEvents.emit('item:equip', {
											ref: item.id,
										});
									}
								}}>
								<ItemIcon
									item={item}
									className={`border ${
										RARITY_BORDER[item.rarity] ??
										'border-yellow-400/50'
									}`}
								/>
							</button>
						</li>
					);
				})}
			</ul>
			{tooltipItem &&
				(() => {
					const item = getItemById(tooltipItem.id);
					if (!item) return null;
					return (
						<PixelPanel
							variant="iron"
							style={{
								top: tooltipItem.y,
								left: tooltipItem.x,
							}}
							className="fixed text-white p-2 z-50 pointer-events-none">
							<p className="text-sm font-semibold">{item.name}</p>
							<p className="text-xs">Type: {item.type}</p>
							<p className="text-xs">{item.description}</p>
							{Object.entries(item.bonuses).length > 0 && (
								<p className="text-xs">
									Bonuses:{' '}
									{Object.entries(item.bonuses)
										.map(([k, v]) => `${k}: +${v}`)
										.join(', ')}
								</p>
							)}
						</PixelPanel>
					);
				})()}
		</div>
	);
}
