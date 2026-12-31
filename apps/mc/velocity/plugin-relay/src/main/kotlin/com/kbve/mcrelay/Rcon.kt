package com.kbve.mcrelay

import java.io.DataInputStream
import java.io.EOFException
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets

/** One Source RCON exchange: connect, authenticate, run one command, close. */
object Rcon {
    private const val AUTH = 3
    private const val EXEC = 2
    private const val MAX_PACKET = 4110

    fun run(host: String, port: Int, password: String, command: String, timeoutMs: Int = 5_000): String {
        Socket().use { s ->
            s.connect(InetSocketAddress(host, port), timeoutMs)
            s.soTimeout = timeoutMs
            val out = s.getOutputStream()
            val input = DataInputStream(s.getInputStream())

            out.write(packet(1, AUTH, password))
            out.flush()
            var auth = read(input)
            if (auth.type == 0) auth = read(input)
            if (auth.id == -1) throw IOException("RCON refused the password")

            out.write(packet(2, EXEC, command))
            out.flush()
            return read(input).body
        }
    }

    internal data class Packet(val id: Int, val type: Int, val body: String)

    internal fun packet(id: Int, type: Int, body: String): ByteArray {
        val bytes = body.toByteArray(StandardCharsets.UTF_8)
        val buf = ByteBuffer.allocate(4 + 4 + 4 + bytes.size + 2).order(ByteOrder.LITTLE_ENDIAN)
        buf.putInt(4 + 4 + bytes.size + 2).putInt(id).putInt(type).put(bytes).put(0).put(0)
        return buf.array()
    }

    internal fun read(input: DataInputStream): Packet {
        val head = ByteArray(4)
        input.readFully(head)
        val length = ByteBuffer.wrap(head).order(ByteOrder.LITTLE_ENDIAN).int
        if (length < 10 || length > MAX_PACKET) throw IOException("RCON packet of $length bytes")
        val rest = ByteArray(length)
        try {
            input.readFully(rest)
        } catch (e: EOFException) {
            throw IOException("RCON closed mid-packet", e)
        }
        val buf = ByteBuffer.wrap(rest).order(ByteOrder.LITTLE_ENDIAN)
        val id = buf.int
        val type = buf.int
        val body = String(rest, 8, length - 10, StandardCharsets.UTF_8)
        return Packet(id, type, body)
    }
}

/** `lobby=host:25575,mc=host:25575` from `MC_RCON_TARGETS`. */
fun parseRconTargets(spec: String?): Map<String, Pair<String, Int>> =
    spec.orEmpty().split(',').mapNotNull { entry ->
        val (name, addr) = entry.trim().split('=', limit = 2).takeIf { it.size == 2 } ?: return@mapNotNull null
        val host = addr.substringBeforeLast(':')
        val port = addr.substringAfterLast(':').toIntOrNull() ?: return@mapNotNull null
        if (name.isBlank() || host.isBlank()) null else name.trim() to (host to port)
    }.toMap()
