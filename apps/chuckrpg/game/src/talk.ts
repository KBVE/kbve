import { token } from './account';
import { blip } from './blip';
import { Chat } from './chat';
import { settings } from './settings';

/** The one chat there is, from the first frame of play on. */
export const chat = new Chat(token);
chat.heard = () => settings.chime && blip();
