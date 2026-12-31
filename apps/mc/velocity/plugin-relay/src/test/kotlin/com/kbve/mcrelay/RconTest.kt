package com.kbve.mcrelay

import java.io.DataInputStream
import java.io.IOException
import java.net.ServerSocket
import kotlin.concurrent.thread
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

class RconTest {
    private fun fakeServer(password: String, reply: String): ServerSocket {
        val server = ServerSocket(0)
        thread(isDaemon = true) {
            server.accept().use { s ->
                val input = DataInputStream(s.getInputStream())
                val out = s.getOutputStream()
                val auth = Rcon.read(input)
                val ok = auth.type == 3 && auth.body == password
                out.write(Rcon.packet(if (ok) auth.id else -1, 2, ""))
                if (!ok) return@use
                val cmd = Rcon.read(input)
                out.write(Rcon.packet(cmd.id, 0, "$reply:${cmd.body}"))
            }
        }
        return server
    }

    @Test
    fun runs_a_command_after_authenticating() {
        fakeServer("pw", "done").use { s ->
            assertEquals("done:list", Rcon.run("127.0.0.1", s.localPort, "pw", "list"))
        }
    }

    @Test
    fun a_wrong_password_is_an_error() {
        fakeServer("pw", "done").use { s ->
            assertFailsWith<IOException> { Rcon.run("127.0.0.1", s.localPort, "nope", "list") }
        }
    }

    @Test
    fun targets_parse_from_env() {
        assertEquals(
            mapOf("lobby" to ("mc-lobby-backend" to 25575), "mc" to ("a.b.svc" to 25575)),
            parseRconTargets(" lobby=mc-lobby-backend:25575, mc=a.b.svc:25575 ,bad,x=y:z"),
        )
        assertEquals(emptyMap(), parseRconTargets(null))
    }
}
