import { useMemo, useState } from 'react';
import { iconCandidates, iconMeta, kindGradient, kindInitial } from './itemIcon';

type Props = {
	itemRef: Record<string, unknown> | null | undefined;
	size?: number;
	className?: string;
};

export function ItemIcon({ itemRef, size = 64, className }: Props) {
	const [errIdx, setErrIdx] = useState(0);
	const meta = useMemo(() => iconMeta(itemRef), [itemRef]);
	const candidates = iconCandidates(itemRef);
	const src = candidates[errIdx];
	const exhausted = errIdx >= candidates.length;

	if (candidates.length > 0 && !exhausted) {
		return (
			<div
				className={`kbve-item-icon kbve-item-icon--mc${className ? ` ${className}` : ''}`}
				style={{ width: size, height: size }}>
				<img
					src={src}
					alt={`${meta.kind} ${meta.id}`}
					width={size}
					height={size}
					onError={() => setErrIdx((i) => i + 1)}
					style={{
						imageRendering: 'pixelated',
						width: '100%',
						height: '100%',
					}}
					loading="lazy"
				/>
			</div>
		);
	}

	return (
		<div
			className={`kbve-item-icon kbve-item-icon--placeholder${className ? ` ${className}` : ''}`}
			style={{
				width: size,
				height: size,
				background: kindGradient(meta.kind),
			}}
			aria-label={`${meta.kind} ${meta.id || 'unknown'}`}>
			<span style={{ fontSize: size * 0.42 }}>
				{kindInitial(meta.kind)}
			</span>
		</div>
	);
}

export default ItemIcon;
