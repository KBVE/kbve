package com.kbve.mcrelay

import org.slf4j.Logger
import java.io.BufferedReader
import java.io.BufferedWriter
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.net.InetSocketAddress
import java.net.Socket
import java.net.SocketTimeoutException
import java.nio.charset.StandardCharsets

/** A reconnecting IRC client: joins [channels], hands each PRIVMSG line to [onLine]. */
class IrcLink(
    private val host: String,
    private val port: Int,
    private val nick: String,
    private val password: String?,
    private val channels: List<String>,
    private val logger: Logger,
    private val onLine: (String, String) -> Unit,
) {
    @Volatile private var running = false
    @Volatile private var writer: BufferedWriter? = null
    @Volatile private var socket: Socket? = null
    @Volatile var currentNick: String = nick
        private set
    private val writeLock = Any()
    private var thread: Thread? = null

    fun start() {
        running = true
        thread = Thread(::loop, "kbve-mc-relay-irc").apply {
            isDaemon = true
            start()
        }
    }

    fun stop() {
        running = false
        sendRaw("QUIT :proxy stopping")
        runCatching { socket?.close() }
        thread?.interrupt()
    }

    /** Drops the line when not registered; the relay is best-effort, like the Discord side. */
    fun sendRaw(line: String): Boolean {
        val w = writer ?: return false
        return synchronized(writeLock) {
            runCatching {
                w.write(line)
                w.write("\r\n")
                w.flush()
            }.isSuccess
        }
    }

    private fun loop() {
        var backoffMs = 5_000L
        while (running) {
            try {
                session()
                backoffMs = 5_000L
            } catch (e: Exception) {
                if (running) logger.warn("IRC link to {}:{} dropped: {}", host, port, e.message)
            } finally {
                writer = null
                runCatching { socket?.close() }
            }
            if (!running) break
            try {
                Thread.sleep(backoffMs)
            } catch (_: InterruptedException) {
                break
            }
            backoffMs = (backoffMs * 2).coerceAtMost(60_000L)
        }
    }

    private fun session() {
        val s = Socket()
        socket = s
        s.connect(InetSocketAddress(host, port), 10_000)
        s.soTimeout = READ_TIMEOUT_MS
        val reader = BufferedReader(InputStreamReader(s.getInputStream(), StandardCharsets.UTF_8))
        val w = BufferedWriter(OutputStreamWriter(s.getOutputStream(), StandardCharsets.UTF_8))
        currentNick = nick
        synchronized(writeLock) {
            if (!password.isNullOrEmpty()) w.write("PASS $password\r\n")
            w.write("NICK $nick\r\nUSER $nick 0 * :KBVE Minecraft relay\r\n")
            w.flush()
        }
        writer = w

        var pinged = false
        while (running) {
            val line = try {
                reader.readLine() ?: return
            } catch (_: SocketTimeoutException) {
                if (pinged) throw SocketTimeoutException("no reply to PING")
                pinged = true
                sendRaw("PING :keepalive")
                continue
            }
            pinged = false
            handle(line)
        }
    }

    private fun handle(line: String) {
        if (line.startsWith("PING ")) {
            sendRaw("PONG " + line.substring(5))
            return
        }
        val parts = line.split(' ', limit = 4)
        when (parts.getOrNull(1)) {
            "001" -> {
                logger.info("IRC registered as {} on {}:{}, joining {}", currentNick, host, port, channels)
                sendRaw("JOIN " + channels.joinToString(","))
            }
            "433" -> {
                currentNick = currentNick + "_"
                sendRaw("NICK $currentNick")
            }
            "PRIVMSG" -> onLine(line, currentNick)
        }
    }

    companion object {
        private const val READ_TIMEOUT_MS = 120_000
    }
}
