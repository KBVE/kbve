package com.kbve.mcrelay

import org.slf4j.helpers.NOPLogger
import java.io.BufferedReader
import java.io.InputStreamReader
import java.io.PrintWriter
import java.net.ServerSocket
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class IrcLinkTest {
    @Test
    fun registers_joins_answers_ping_and_delivers_privmsg() {
        ServerSocket(0).use { server ->
            val received = LinkedBlockingQueue<Pair<String, String>>()
            val link = IrcLink(
                host = "127.0.0.1",
                port = server.localPort,
                nick = "mc-velocity",
                password = null,
                channels = listOf("#general"),
                logger = NOPLogger.NOP_LOGGER,
                onLine = { line, nick -> received.put(line to nick) },
            )
            link.start()
            try {
                server.soTimeout = 5_000
                val client = server.accept()
                client.soTimeout = 5_000
                val input = BufferedReader(InputStreamReader(client.getInputStream()))
                val output = PrintWriter(client.getOutputStream(), true)

                assertEquals("NICK mc-velocity", input.readLine())
                assertTrue(input.readLine().startsWith("USER mc-velocity "))

                output.print(":ergo 433 * mc-velocity :Nickname is already in use\r\n")
                output.flush()
                assertEquals("NICK mc-velocity_", input.readLine())

                output.print(":ergo 001 mc-velocity_ :Welcome\r\n")
                output.flush()
                assertEquals("JOIN #general", input.readLine())

                output.print("PING :ergo.test\r\n")
                output.flush()
                assertEquals("PONG :ergo.test", input.readLine())

                val line = ":relay!u@h PRIVMSG #general :[CHAT] Ana@discord: hi"
                output.print("$line\r\n")
                output.flush()
                assertEquals(line to "mc-velocity_", received.poll(5, TimeUnit.SECONDS))

                assertTrue(link.sendRaw(RelayLine.chat("Steve", "minecraft", "#general", "yo")))
                assertEquals("PRIVMSG #general :[CHAT] Steve@minecraft: yo", input.readLine())
            } finally {
                link.stop()
            }
        }
    }
}
