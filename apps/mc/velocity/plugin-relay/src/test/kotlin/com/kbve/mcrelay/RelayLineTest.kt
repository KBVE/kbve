package com.kbve.mcrelay

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

// Vectors from crates/bevy_chat/src/client_native.rs, so both sides read the same line the same way.
class RelayLineTest {
    @Test
    fun chat_from_discord() {
        val msg = RelayLine.parse(":Player1!user@host PRIVMSG #global :[CHAT] Player1@discord: hello", "bot-nick")!!
        assertEquals(RelayMessage("CHAT", "Player1", "discord", "#global", "hello"), msg)
    }

    @Test
    fun plain_irc_line_falls_back_to_chat() {
        val msg = RelayLine.parse(":Someone!user@host PRIVMSG #global :just a plain message", "bot-nick")!!
        assertEquals(RelayMessage("CHAT", "Someone", "irc", "#global", "just a plain message"), msg)
    }

    @Test
    fun own_echo_is_ignored() {
        assertNull(RelayLine.parse(":bot-nick!user@host PRIVMSG #global :my own echo", "bot-nick"))
    }

    @Test
    fun event_tag_survives() {
        val msg = RelayLine.parse(":mud-abc!user@host PRIVMSG #world-events :[EVENT:KILL] Hero@discord: slew the boss", "iso-42")!!
        assertEquals("EVENT:KILL", msg.tag)
        assertEquals("Hero", msg.sender)
        assertEquals("#world-events", msg.channel)
    }

    @Test
    fun sender_with_at_sign_keeps_last_at_as_platform() {
        val msg = RelayLine.parse(":r!u@h PRIVMSG #general :[CHAT] a@b@discord: hi", "mc-velocity")!!
        assertEquals("a@b", msg.sender)
        assertEquals("discord", msg.platform)
    }

    @Test
    fun a_name_with_its_own_mark_gets_no_second_tag() {
        val origin = { who: String -> RelayLine.parse(":r!u@h PRIVMSG #general :[CHAT] $who: hi", "mc-velocity")!!.origin }
        assertEquals("", origin("[LC] ann@irc"))
        assertEquals("[irc] ", origin("ann@irc"))
        assertEquals("[discord] ", origin("[LC] ann@discord"))
    }

    @Test
    fun non_privmsg_is_ignored() {
        assertNull(RelayLine.parse(":ergo 001 mc-velocity :Welcome", "mc-velocity"))
        assertNull(RelayLine.parse("PING :ergo", "mc-velocity"))
    }

    @Test
    fun outbound_chat_matches_bevy_chat() {
        assertEquals(
            "PRIVMSG #general :[CHAT] Steve@minecraft: hello",
            RelayLine.chat("Steve", "minecraft", "#general", "hello"),
        )
    }

    @Test
    fun outbound_strips_line_breaks_and_caps_length() {
        val line = RelayLine.chat("Steve", "minecraft", "#general", "a\r\nPRIVMSG #x :b" + "z".repeat(500))
        assertEquals(false, line.contains('\n') || line.contains('\r'))
        assertEquals(RelayLine.MAX_CONTENT, line.substringAfter("Steve@minecraft: ").length)
    }
}
