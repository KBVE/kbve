import { bindOnLoad } from '../dashboard/binder';
import { bindReelConsole } from './reelConsoleBind';
import { bindReelFind } from './reelFindBind';
import { bindReelPlayer } from './reelPlayerBind';
import { bindReelHealth } from './reelHealthBind';

// Dynamic-import target: reelService pulls in browser-only auth code.
bindOnLoad('[data-reel-health]', bindReelHealth);
bindOnLoad('[data-rl-find]', bindReelFind);
bindOnLoad('[data-reel-library]', bindReelConsole);
bindOnLoad('[data-reel-player]', bindReelPlayer);
