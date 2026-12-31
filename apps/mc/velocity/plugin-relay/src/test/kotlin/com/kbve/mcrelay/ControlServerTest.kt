package com.kbve.mcrelay

import com.google.gson.JsonParser
import org.slf4j.helpers.NOPLogger
import java.net.URI
import java.net.http.HttpClient
import java.net.http.HttpRequest
import java.net.http.HttpResponse
import java.util.concurrent.CompletableFuture
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals

class ControlServerTest {
    private val calls = mutableListOf<String>()
    private val api = object : ControlApi {
        override fun roster() = listOf("lobby" to listOf("Alex"), "mc" to emptyList<String>())
        override fun exec(target: String, command: String, actor: String): CompletableFuture<ExecOutcome> {
            calls += "exec $target $command $actor"
            return CompletableFuture.completedFuture(ExecOutcome(true, "done", if (target == "@Alex") "lobby" else target))
        }
        override fun tell(player: String, sender: String, message: String): String? {
            calls += "tell $player $sender $message"
            return if (player == "Alex") null else "$player is not online"
        }
        override fun say(sender: String, message: String): String? {
            calls += "say $sender $message"
            return null
        }
    }
    private lateinit var server: ControlServer
    private val http = HttpClient.newHttpClient()

    @BeforeTest
    fun start() {
        server = ControlServer(0, "s3cret", api, NOPLogger.NOP_LOGGER).also { it.start() }
    }

    @AfterTest
    fun stop() = server.stop()

    private fun call(method: String, path: String, body: String? = null, token: String = "s3cret"): Pair<Int, String> {
        val req = HttpRequest.newBuilder(URI("http://127.0.0.1:${server.boundPort}$path"))
            .header("Authorization", "Bearer $token")
            .method(method, body?.let { HttpRequest.BodyPublishers.ofString(it) } ?: HttpRequest.BodyPublishers.noBody())
            .build()
        val resp = http.send(req, HttpResponse.BodyHandlers.ofString())
        return resp.statusCode() to resp.body()
    }

    @Test
    fun wrong_token_is_refused_before_any_route_runs() {
        assertEquals(401, call("POST", "/v1/say", """{"message":"hi"}""", token = "nope").first)
        assertEquals(emptyList(), calls)
    }

    @Test
    fun roster_lists_every_backend() {
        val (status, body) = call("GET", "/v1/roster")
        assertEquals(200, status)
        assertEquals(
            JsonParser.parseString("""{"servers":[{"server":"lobby","players":["Alex"]},{"server":"mc","players":[]}]}"""),
            JsonParser.parseString(body),
        )
    }

    @Test
    fun exec_passes_actor_and_returns_resolved_target() {
        val (status, body) = call("POST", "/v1/exec", """{"target":"@Alex","command":"kick Alex","actor":"staff#1"}""")
        assertEquals(200, status)
        assertEquals(JsonParser.parseString("""{"ok":true,"output":"done","target":"lobby"}"""), JsonParser.parseString(body))
        assertEquals(listOf("exec @Alex kick Alex staff#1"), calls)
    }

    @Test
    fun exec_without_command_is_a_bad_request() {
        assertEquals(400, call("POST", "/v1/exec", """{"target":"proxy"}""").first)
        assertEquals(400, call("POST", "/v1/exec", "not json").first)
    }

    @Test
    fun tell_to_an_absent_player_is_not_found() {
        val (status, body) = call("POST", "/v1/tell", """{"player":"Steve","sender":"h","message":"hi"}""")
        assertEquals(404, status)
        assertEquals(JsonParser.parseString("""{"ok":false,"error":"Steve is not online"}"""), JsonParser.parseString(body))
        assertEquals(200, call("POST", "/v1/tell", """{"player":"Alex","sender":"h","message":"hi"}""").first)
    }

    @Test
    fun another_game_is_refused_and_mc_is_served() {
        val (status, body) = call("POST", "/v1/say", """{"sender":"h","message":"hi","game":"chuckrpg"}""")
        assertEquals(400, status)
        assertEquals(JsonParser.parseString("""{"ok":false,"error":"this endpoint serves mc, not chuckrpg"}"""), JsonParser.parseString(body))
        assertEquals(emptyList(), calls)
        assertEquals(200, call("POST", "/v1/say", """{"sender":"h","message":"hi","game":"mc"}""").first)
    }

    @Test
    fun unknown_route_is_not_found() {
        assertEquals(404, call("GET", "/v1/nope").first)
    }
}
