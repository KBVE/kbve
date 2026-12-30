import { bindOnLoad } from '../dashboard/binder';
import { bindMediaHub } from './mediaHubBind';
import { bindReelHealth } from './reelHealthBind';

// Dynamic-import target: both pull in browser-only auth code.
bindOnLoad('[data-media-hub]', bindMediaHub);
bindOnLoad('[data-reel-health]', bindReelHealth);
