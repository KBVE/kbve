package com.kbve.geoatlas

import android.content.Context
import android.graphics.Bitmap
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.Image
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.os.Handler
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.text.Text
import com.google.mlkit.vision.text.TextRecognition
import com.google.mlkit.vision.text.latin.TextRecognizerOptions

/**
 * Reads the shared app's text about once a second. A frame lives in memory
 * until its text is out and is never written anywhere.
 */
internal class ScreenReader(
    context: Context,
    private val projection: MediaProjection,
    private val handler: Handler,
    private val paused: () -> Boolean,
    private val onText: (Array<String>) -> Unit,
    private val onEnd: () -> Unit,
) {
    private val recognizer = TextRecognition.getClient(TextRecognizerOptions.DEFAULT_OPTIONS)
    private val density = context.resources.displayMetrics.densityDpi
    private var reader = newReader(
        context.resources.displayMetrics.widthPixels,
        context.resources.displayMetrics.heightPixels,
    )
    private var display: VirtualDisplay? = null
    private var visible = true
    private var busy = false
    private var ended = false
    private var last: Array<String>? = null

    private val callback = object : MediaProjection.Callback() {
        override fun onStop() = end()

        override fun onCapturedContentResize(width: Int, height: Int) {
            if (ended || (width == reader.width && height == reader.height)) return
            val old = reader
            reader = newReader(width, height)
            display?.resize(width, height, density)
            display?.surface = reader.surface
            old.close()
        }

        override fun onCapturedContentVisibilityChanged(isVisible: Boolean) {
            visible = isVisible
        }
    }

    fun start() {
        projection.registerCallback(callback, handler)
        display = projection.createVirtualDisplay(
            "geoatlas",
            reader.width,
            reader.height,
            density,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
            reader.surface,
            null,
            handler,
        )
        handler.postDelayed(::tick, EVERY_MS)
    }

    fun stop() {
        projection.stop()
        end()
    }

    private fun end() {
        if (ended) return
        ended = true
        display?.release()
        reader.close()
        recognizer.close()
        onEnd()
    }

    private fun newReader(width: Int, height: Int) =
        ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 2)

    private fun tick() {
        if (ended) return
        handler.postDelayed(::tick, EVERY_MS)
        if (!visible || busy || paused()) return
        val image = reader.acquireLatestImage()
        if (image == null) {
            // A still screen sends no new frame, but it still says the same.
            last?.let(onText)
            return
        }
        val bitmap = image.use(::bitmapOf)
        busy = true
        recognizer.process(InputImage.fromBitmap(bitmap, 0))
            .addOnCompleteListener({ handler.post(it) }) { task ->
                bitmap.recycle()
                busy = false
                if (!ended && task.isSuccessful) {
                    last = linesOf(task.result).also(onText)
                }
            }
    }

    private fun bitmapOf(image: Image): Bitmap {
        val plane = image.planes[0]
        val stride = plane.rowStride / plane.pixelStride
        val padded = Bitmap.createBitmap(stride, image.height, Bitmap.Config.ARGB_8888)
        padded.copyPixelsFromBuffer(plane.buffer)
        if (stride == image.width) return padded
        return Bitmap.createBitmap(padded, 0, 0, image.width, image.height).also { padded.recycle() }
    }

    /** Top to bottom, then left to right among lines of one row. */
    private fun linesOf(text: Text): Array<String> {
        val row = density / 8
        return text.textBlocks
            .flatMap { it.lines }
            .sortedWith(compareBy({ (it.boundingBox?.centerY() ?: 0) / row }, { it.boundingBox?.left ?: 0 }))
            .map { it.text }
            .toTypedArray()
    }

    private companion object {
        const val EVERY_MS = 700L
    }
}
