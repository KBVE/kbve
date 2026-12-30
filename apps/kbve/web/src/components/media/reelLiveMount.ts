import { bindOnLoad } from '../dashboard/binder';
import { bindReelLive } from './reelLiveBind';

// Dynamic-import target: the player and reelService pull in browser-only auth code.
bindOnLoad('[data-reel-live]', bindReelLive);
