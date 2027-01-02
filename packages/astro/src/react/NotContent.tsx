import type { CSSProperties, ReactNode } from 'react';
import { cn } from '../utils/cn';

export interface NotContentProps {
	children?: ReactNode;
	className?: string;
	style?: CSSProperties;
	as?: 'div' | 'span' | 'section';
}

export function NotContent({
	children,
	className,
	style,
	as = 'div',
}: NotContentProps) {
	const Tag = as;
	return (
		<Tag className={cn('not-content', className)} style={style}>
			{children}
		</Tag>
	);
}
