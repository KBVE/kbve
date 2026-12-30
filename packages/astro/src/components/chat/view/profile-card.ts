import { $avatarUrl } from '../auth';
import { $nick } from '../service';
import { nickColor, nickInitial } from '../lib/format';
import { $openProfile, closeProfile, mention } from '../lib/profile';
import { q } from '../lib/dom';
import { mountProfileCard as mountCard } from '../../profile/card';

export function mountProfileCard(root: HTMLElement): void {
	mountCard(q(root, 'profile'), $openProfile, closeProfile, {
		isSelf: (name) => name === $nick.get(),
		selfAvatar: () => $avatarUrl.get(),
		color: nickColor,
		initial: nickInitial,
		actions: (name, isSelf) =>
			isSelf
				? []
				: [
						{
							label: 'Mention in chat',
							onClick: () => {
								mention(name);
								closeProfile();
							},
						},
					],
		deps: [$nick, $avatarUrl],
	});
}
