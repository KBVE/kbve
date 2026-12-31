package com.kbve.mcrelay

/** One relay message, the Kotlin side of `bevy_chat::ChatMessage` without the payload. */
data class RelayMessage(
    val tag: String,
    val sender: String,
    val platform: String,
    val channel: String,
    val content: String,
) {
    /** What leads the name in game; empty for `[LC] ann`, whose name already says its network. */
    val origin: String
        get() = if (platform == "irc" && sender.startsWith('[') && "] " in sender) "" else "[$platform] "
}

/** The relay's IRC line format, as `crates/bevy_chat/src/message.rs` writes and reads it. */
object RelayLine {
    const val MAX_CONTENT = 350

    fun chat(sender: String, platform: String, channel: String, content: String): String =
        privmsg(RelayMessage("CHAT", sender, platform, channel, content))

    fun privmsg(msg: RelayMessage): String =
        "PRIVMSG ${msg.channel} :[${msg.tag}] ${clean(msg.sender)}@${msg.platform}: ${clean(msg.content).take(MAX_CONTENT)}"

    /** A raw `:nick!user@host PRIVMSG #chan :text` line; null for anything else or our own echo. */
    fun parse(line: String, ownNick: String): RelayMessage? {
        val body = line.removePrefix(":").takeIf { it.length < line.length } ?: return null
        val space = body.indexOf(' ').takeIf { it > 0 } ?: return null
        val nick = body.substring(0, space).substringBefore('!')
        if (nick.equals(ownNick, ignoreCase = true)) return null
        val rest = body.substring(space + 1).removePrefix("PRIVMSG ")
        if (rest.length == body.length - space - 1) return null
        val split = rest.indexOf(" :").takeIf { it > 0 } ?: return null
        val channel = rest.substring(0, split)
        val text = rest.substring(split + 2)
        return tagged(channel, text) ?: RelayMessage("CHAT", nick, "irc", channel, text)
    }

    private fun tagged(channel: String, text: String): RelayMessage? {
        if (!text.startsWith('[')) return null
        val close = text.indexOf("] ").takeIf { it > 1 } ?: return null
        val tag = text.substring(1, close)
        val rest = text.substring(close + 2)
        val colon = rest.indexOf(": ").takeIf { it >= 0 } ?: return null
        val who = rest.substring(0, colon)
        val at = who.lastIndexOf('@')
        val sender = if (at >= 0) who.substring(0, at) else who
        val platform = if (at >= 0) who.substring(at + 1) else "unknown"
        return RelayMessage(tag, sender, platform, channel, rest.substring(colon + 2))
    }

    private fun clean(s: String): String =
        s.replace('\r', ' ').replace('\n', ' ').replace('\u0000', ' ').trim()
}
