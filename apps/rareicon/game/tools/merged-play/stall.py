"""How long a frame must stall before lightyear's checkpoint assert kills a
debug client. One fresh player per length, on a world nobody else is in."""

import sys
import time

from rig import Bot, Server

server = Server(fresh=True)
for ms in [int(word) for word in sys.argv[1:]] or [500, 1000, 2000, 2800]:
    bot = Bot(name=f"stall-{ms}", secret=f"{ms:064x}"[-64:])
    bot.joined()
    bot.settled()
    time.sleep(4)
    bot.line(f"stall {ms}")
    time.sleep(ms / 1000 + 6)
    code = bot.proc.poll()
    print("stall", ms, "client", "alive" if code is None else f"exited {code}", flush=True)
    bot.quit()
server.stop()
