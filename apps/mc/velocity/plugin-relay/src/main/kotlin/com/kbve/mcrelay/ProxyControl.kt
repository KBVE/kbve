package com.kbve.mcrelay

import com.velocitypowered.api.proxy.ProxyServer
import net.kyori.adventure.text.Component
import net.kyori.adventure.text.format.NamedTextColor
import org.slf4j.Logger
import java.util.concurrent.CompletableFuture

class ProxyControl(
    private val server: ProxyServer,
    private val logger: Logger,
    private val backend: BackendExec,
) : ControlApi {

    override fun roster(): List<Pair<String, List<String>>> =
        server.allServers
            .map { rs -> rs.serverInfo.name to rs.playersConnected.map { it.username }.sorted() }
            .sortedBy { it.first }

    override fun exec(target: String, command: String, actor: String): CompletableFuture<ExecOutcome> {
        logger.info("control exec actor={} target={} cmd={}", actor.ifBlank { "?" }, target, command)
        val resolved = if (target.startsWith("@")) {
            val name = target.substring(1)
            val player = server.allPlayers.firstOrNull { it.username.equals(name, ignoreCase = true) }
                ?: return done(false, "$name is not online", target)
            player.currentServer.map { it.serverInfo.name }.orElse(null)
                ?: return done(false, "$name is not on a backend", target)
        } else {
            target
        }
        if (resolved == PROXY) return onProxy(command)
        if (server.getServer(resolved).isEmpty) return done(false, "no backend named $resolved", resolved)
        return backend.run(resolved, command).thenApply { ExecOutcome(it.ok, it.output, resolved) }
    }

    override fun tell(player: String, sender: String, message: String): String? {
        if (player.isBlank() || message.isBlank()) return "player and message are required"
        val target = server.allPlayers.firstOrNull { it.username.equals(player, ignoreCase = true) }
            ?: return "$player is not online"
        target.sendMessage(
            Component.text("[DM from ${sender.ifBlank { "staff" }}] ${message.take(RelayLine.MAX_CONTENT)}", NamedTextColor.LIGHT_PURPLE),
        )
        return null
    }

    override fun say(sender: String, message: String): String? {
        if (message.isBlank()) return "message is required"
        logger.info("control say sender={} msg={}", sender.ifBlank { "?" }, message)
        val line = Component.text("[Staff] ${message.take(RelayLine.MAX_CONTENT)}", NamedTextColor.RED)
        for (player in server.allPlayers) player.sendMessage(line)
        return null
    }

    private fun onProxy(command: String): CompletableFuture<ExecOutcome> {
        val source = BufferedConsoleSource(server.consoleCommandSource)
        return server.commandManager.executeAsync(source, command)
            .handle { ran, err ->
                when {
                    err != null -> ExecOutcome(false, err.message ?: err.javaClass.simpleName, PROXY)
                    ran != true -> ExecOutcome(false, "unknown or rejected command", PROXY)
                    else -> ExecOutcome(true, source.captured, PROXY)
                }
            }
    }

    private fun done(ok: Boolean, output: String, target: String) =
        CompletableFuture.completedFuture(ExecOutcome(ok, output, target))

    companion object {
        const val PROXY = "proxy"
    }
}
