package com.kbve.mcrelay

import com.google.inject.Inject
import com.velocitypowered.api.event.Subscribe
import com.velocitypowered.api.event.connection.PluginMessageEvent
import com.velocitypowered.api.event.player.PlayerChatEvent
import com.velocitypowered.api.event.proxy.ProxyInitializeEvent
import com.velocitypowered.api.event.proxy.ProxyShutdownEvent
import com.velocitypowered.api.plugin.Plugin
import com.velocitypowered.api.proxy.ProxyServer
import com.velocitypowered.api.proxy.messages.MinecraftChannelIdentifier
import net.kyori.adventure.text.Component
import net.kyori.adventure.text.format.NamedTextColor
import org.slf4j.Logger

/** Minecraft chat on the KBVE relay, both ways, and the staff control endpoint. */
@Plugin(
    id = "kbve-mc-relay",
    name = "KBVE MC Relay",
    version = "0.5.0",
    description = "Carries network chat over the KBVE IRC relay and serves the staff control endpoint.",
    authors = ["kbve"],
)
class KbveMcRelay @Inject constructor(
    private val server: ProxyServer,
    private val logger: Logger,
) {
    private val relayChannel = MinecraftChannelIdentifier.create("kbve", "relay-events")
    private var link: IrcLink? = null
    private var chatChannel = DEFAULT_CHANNEL
    private var backendExec: BackendExec? = null
    private var control: ControlServer? = null

    @Subscribe
    fun onProxyInit(event: ProxyInitializeEvent) {
        server.channelRegistrar.register(relayChannel)
        startControl()
        val host = System.getenv("IRC_HOST")
        if (host.isNullOrBlank()) {
            logger.info("KBVE MC Relay: IRC_HOST unset, relay off")
            return
        }
        chatChannel = System.getenv("IRC_CHAT_CHANNEL")?.takeIf { it.isNotBlank() } ?: DEFAULT_CHANNEL
        val irc = IrcLink(
            host = host,
            port = System.getenv("IRC_PORT")?.toIntOrNull() ?: 6667,
            nick = System.getenv("IRC_NICK")?.takeIf { it.isNotBlank() } ?: "mc-velocity",
            password = System.getenv("IRC_PASSWORD"),
            channels = listOf(chatChannel),
            logger = logger,
            onLine = ::onIrcLine,
        )
        irc.start()
        link = irc
    }

    @Subscribe
    fun onProxyShutdown(event: ProxyShutdownEvent) {
        link?.stop()
        control?.stop()
    }

    @Subscribe
    fun onPluginMessage(event: PluginMessageEvent) {
        backendExec?.onPluginMessage(event)
    }

    @Subscribe
    fun onPlayerChat(event: PlayerChatEvent) {
        val irc = link ?: return
        if (!event.result.isAllowed) return
        irc.sendRaw(RelayLine.chat(event.player.username, PLATFORM, chatChannel, event.message))
    }

    private fun startControl() {
        val token = System.getenv("MC_CONTROL_TOKEN")
        if (token.isNullOrBlank()) {
            logger.info("KBVE MC Relay: MC_CONTROL_TOKEN unset, control endpoint off")
            return
        }
        val exec = BackendExec(
            server,
            logger,
            relayChannel,
            rcon = parseRconTargets(System.getenv("MC_RCON_TARGETS")),
            rconPassword = System.getenv("MC_RCON_PASSWORD"),
        )
        backendExec = exec
        val port = System.getenv("MC_CONTROL_PORT")?.toIntOrNull() ?: DEFAULT_CONTROL_PORT
        control = ControlServer(port, token, ProxyControl(server, logger, exec), logger).also { it.start() }
    }

    private fun onIrcLine(line: String, ownNick: String) {
        val msg = RelayLine.parse(line, ownNick) ?: return
        if (msg.channel != chatChannel || msg.tag != "CHAT" || msg.platform == PLATFORM) return
        val component = Component.text()
            .append(Component.text(msg.origin, NamedTextColor.DARK_GRAY))
            .append(Component.text(msg.sender, NamedTextColor.AQUA))
            .append(Component.text(": ", NamedTextColor.DARK_GRAY))
            .append(Component.text(msg.content.take(RelayLine.MAX_CONTENT), NamedTextColor.WHITE))
            .build()
        for (player in server.allPlayers) player.sendMessage(component)
    }

    companion object {
        const val PLATFORM = "minecraft"
        const val DEFAULT_CHANNEL = "#general"
        const val DEFAULT_CONTROL_PORT = 8090
    }
}
