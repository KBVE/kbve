package com.kbve.mcrelay

import com.velocitypowered.api.command.CommandSource
import com.velocitypowered.api.permission.Tristate
import net.kyori.adventure.text.Component
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer

/** The console, with every reply captured as plain text so a proxy command can return its output. */
class BufferedConsoleSource(private val delegate: CommandSource) : CommandSource {
    private val buffer = StringBuffer()

    val captured: String get() = buffer.toString().trimEnd()

    override fun sendMessage(message: Component) {
        buffer.append(PlainTextComponentSerializer.plainText().serialize(message)).append('\n')
    }

    override fun getPermissionValue(permission: String): Tristate = delegate.getPermissionValue(permission)
}
