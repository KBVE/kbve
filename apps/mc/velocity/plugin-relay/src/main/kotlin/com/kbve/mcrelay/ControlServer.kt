package com.kbve.mcrelay

import com.google.gson.Gson
import com.google.gson.JsonObject
import com.google.gson.JsonParser
import com.sun.net.httpserver.HttpExchange
import com.sun.net.httpserver.HttpServer
import org.slf4j.Logger
import java.net.InetSocketAddress
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
import java.util.concurrent.CompletableFuture
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** The proxy side of `schemas/proto/kbve/platform/v1/gameops.proto`, for the game `mc`. */
interface ControlApi {
    fun roster(): List<Pair<String, List<String>>>
    fun exec(target: String, command: String, actor: String): CompletableFuture<ExecOutcome>
    fun tell(player: String, sender: String, message: String): String?
    fun say(sender: String, message: String): String?
}

data class ExecOutcome(val ok: Boolean, val output: String, val target: String)

/** Proto3 JSON over HTTP, one bearer token. Every route answers 200 with its message or 4xx with GameControlAck. */
class ControlServer(
    private val port: Int,
    token: String,
    private val api: ControlApi,
    private val logger: Logger,
) {
    private val expected = "Bearer $token".toByteArray(StandardCharsets.UTF_8)
    private val gson = Gson()
    private var http: HttpServer? = null
    private val pool = Executors.newFixedThreadPool(4) { r -> Thread(r, "kbve-mc-relay-control").apply { isDaemon = true } }

    val boundPort: Int get() = http?.address?.port ?: port

    fun start() {
        val server = HttpServer.create(InetSocketAddress(port), 0)
        server.executor = pool
        server.createContext("/") { ex ->
            try {
                handle(ex)
            } catch (e: Exception) {
                logger.warn("control request {} {} failed", ex.requestMethod, ex.requestURI.path, e)
                runCatching { reply(ex, 500, ack(false, "internal error")) }
            } finally {
                ex.close()
            }
        }
        server.start()
        http = server
        logger.info("KBVE MC Relay control listening on :{}", boundPort)
    }

    fun stop() {
        http?.stop(0)
        pool.shutdownNow()
    }

    private fun handle(ex: HttpExchange) {
        val auth = ex.requestHeaders.getFirst("Authorization")?.toByteArray(StandardCharsets.UTF_8) ?: ByteArray(0)
        if (!MessageDigest.isEqual(auth, expected)) {
            reply(ex, 401, ack(false, "unauthorized"))
            return
        }
        when ("${ex.requestMethod} ${ex.requestURI.path}") {
            "GET /v1/roster" -> {
                val servers = api.roster().map { (name, players) ->
                    JsonObject().apply {
                        addProperty("server", name)
                        add("players", gson.toJsonTree(players))
                    }
                }
                reply(ex, 200, JsonObject().apply { add("servers", gson.toJsonTree(servers)) })
            }
            "POST /v1/exec" -> {
                val body = body(ex) ?: return reply(ex, 400, ack(false, "body is not a JSON object"))
                otherGame(body)?.let { return reply(ex, 400, ack(false, it)) }
                val target = body.str("target")
                val command = body.str("command")
                if (target.isBlank() || command.isBlank()) return reply(ex, 400, ack(false, "target and command are required"))
                val outcome = api.exec(target, command, body.str("actor"))
                    .get(BackendExec.TIMEOUT_SECONDS + 5, TimeUnit.SECONDS)
                reply(ex, 200, JsonObject().apply {
                    addProperty("ok", outcome.ok)
                    addProperty("output", outcome.output)
                    addProperty("target", outcome.target)
                })
            }
            "POST /v1/tell" -> {
                val body = body(ex) ?: return reply(ex, 400, ack(false, "body is not a JSON object"))
                otherGame(body)?.let { return reply(ex, 400, ack(false, it)) }
                val error = api.tell(body.str("player"), body.str("sender"), body.str("message"))
                reply(ex, if (error == null) 200 else 404, ack(error == null, error))
            }
            "POST /v1/say" -> {
                val body = body(ex) ?: return reply(ex, 400, ack(false, "body is not a JSON object"))
                otherGame(body)?.let { return reply(ex, 400, ack(false, it)) }
                val error = api.say(body.str("sender"), body.str("message"))
                reply(ex, if (error == null) 200 else 400, ack(error == null, error))
            }
            else -> reply(ex, 404, ack(false, "no such route"))
        }
    }

    private fun body(ex: HttpExchange): JsonObject? {
        val text = ex.requestBody.readNBytes(MAX_BODY).toString(StandardCharsets.UTF_8)
        return runCatching { JsonParser.parseString(text).asJsonObject }.getOrNull()
    }

    /** Empty `game` means this proxy's own; any other is refused. */
    private fun otherGame(body: JsonObject): String? {
        val game = body.str("game")
        return if (game.isEmpty() || game == GAME) null else "this endpoint serves $GAME, not $game"
    }

    private fun ack(ok: Boolean, error: String?): JsonObject = JsonObject().apply {
        addProperty("ok", ok)
        if (!error.isNullOrEmpty()) addProperty("error", error)
    }

    private fun reply(ex: HttpExchange, status: Int, json: JsonObject) {
        val bytes = json.toString().toByteArray(StandardCharsets.UTF_8)
        ex.responseHeaders.set("Content-Type", "application/json")
        ex.sendResponseHeaders(status, bytes.size.toLong())
        ex.responseBody.use { it.write(bytes) }
    }

    private fun JsonObject.str(key: String): String =
        get(key)?.takeIf { it.isJsonPrimitive }?.asString?.trim().orEmpty()

    companion object {
        private const val MAX_BODY = 16 * 1024
        const val GAME = "mc"
    }
}
