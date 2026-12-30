import { bindOnLoad } from './binder';
import { bindVibeshineHost } from './vibeshineHost';
import { bindVibeshineMachine } from './vibeshineMachine';

// Dynamic-import target: vibeshineService pulls in browser-only auth code.
bindOnLoad('[data-vibeshine-host]', bindVibeshineHost);
bindOnLoad('[data-vibeshine-ops]', bindVibeshineMachine);
