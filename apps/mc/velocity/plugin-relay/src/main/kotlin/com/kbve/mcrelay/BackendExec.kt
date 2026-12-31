package com.kbve.mcrelay

import com.google.gson.JsonObject
import com.google.gson.JsonParser
import com.velocitypowered.api.event.connection.PluginMessageEvent
import com.velocitypowered.api.proxy.ProxyServer
import com.velocitypowered.api.proxy.ServerConnection
import com.velocitypowered.api.proxy.messages.ChannelIdentifier
import org.slf4j.Logger
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.util.UUID
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/**
 * Runs a console command on a backend: over RCON where [rcon] names it, otherwise
 * over `kbve:relay-events`, which needs a player on that backend to carry it.
 */
class BackendExec(
    private val server: ProxyServer,
    private val logger: Logger,
    private val channel: ChannelIdentifier,
    private val rcon: Map<String, Pair<String, Int>> = emptyMap(),
    private val rconPassword: String? = null,
) {
    data class Outcome(val ok: Boolean, val output: String)

    private val pending = ConcurrentHashMap<UUID, CompletableFuture<Outcome>>()
    private val rconPool = Executors.newFixedThreadPool(2) { r -> Thread(r, "kbve-mc-relay-rcon").apply { isDaemon = true } }

    fun run(backend: String, command: String): CompletableFuture<Outcome> {
        val target = rcon[backend]
        if (target != null && !rconPassword.isNullOrEmpty()) {
            return CompletableFuture.supplyAsync({
                try {
                    Outcome(true, Rcon.run(target.first, target.second, rconPassword, command))
                } catch (e: Exception) {
                    logger.warn("RCON to {} failed: {}", backend, e.message)
                    Outcome(false, "RCON to $backend failed: ${e.message}")
                }
            }, rconPool)
        }
        val player = server.allPlayers.firstOrNull { p ->
            p.currentServer.map { it.serverInfo.name == backend }.orElse(false)
        } ?: return CompletableFuture.completedFuture(Outcome(false, "nobody is on $backend to carry the command"))

        val correlation = UUID.randomUUID()
        val future = CompletableFuture<Outcome>()
        pending[correlation] = future
        val sent = player.currentServer.map { it.sendPluginMessage(channel, payload(correlation, command)) }.orElse(false)
        if (!sent) {
            pending.remove(correlation)
            return CompletableFuture.completedFuture(Outcome(false, "could not reach $backend"))
        }
        return future
            .completeOnTimeout(Outcome(false, "no response from $backend"), TIMEOUT_SECONDS, TimeUnit.SECONDS)
            .whenComplete { _, _ -> pending.remove(correlation) }
    }

    fun onPluginMessage(event: PluginMessageEvent) {
        if (event.identifier != channel || event.source !is ServerConnection) return
        val obj = runCatching {
            JsonParser.parseString(DataInputStream(event.data.inputStream()).readUTF()).asJsonObject
        }.getOrNull() ?: return
        if (obj.str("type") != "exec_result") return
        val correlation = obj.str("uuid")?.let { runCatching { UUID.fromString(it) }.getOrNull() } ?: return
        val data = obj.get("data")?.takeIf { it.isJsonObject }?.asJsonObject ?: JsonObject()
        val ok = data.get("ok")?.takeIf { it.isJsonPrimitive && it.asJsonPrimitive.isBoolean }?.asBoolean ?: false
        pending.remove(correlation)?.complete(Outcome(ok, data.str("output").orEmpty()))
            ?: logger.debug("exec_result for unknown correlation {}", correlation)
    }

    private fun payload(correlation: UUID, command: String): ByteArray {
        val json = JsonObject().apply {
            addProperty("type", "exec")
            addProperty("uuid", correlation.toString())
            add("data", JsonObject().apply { addProperty("command", command) })
        }
        val out = ByteArrayOutputStream()
        DataOutputStream(out).use { it.writeUTF(json.toString()) }
        return out.toByteArray()
    }

    private fun JsonObject.str(key: String): String? =
        get(key)?.takeIf { it.isJsonPrimitive }?.asString

    companion object {
        const val TIMEOUT_SECONDS = 5L
    }
}
