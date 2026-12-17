package uk.ccez.keys.learn

import android.Manifest
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import android.util.Size
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.core.content.FileProvider
import androidx.core.view.inputmethod.EditorInfoCompat
import androidx.core.view.inputmethod.InputConnectionCompat
import androidx.core.view.inputmethod.InputContentInfoCompat
import java.io.File

/**
 * The latest screenshots, for the clipboard panel (Android doesn't put
 * them on the clipboard). A tap hands one to the app: as an image where
 * the field takes images (chat apps), else onto the clipboard to paste.
 */
object Shots {
    fun allowed(ctx: Context) = ctx.checkSelfPermission(Manifest.permission.READ_MEDIA_IMAGES) == PackageManager.PERMISSION_GRANTED

    /** Screenshots of the last day, newest first. */
    fun recent(ctx: Context, n: Int = 6): List<Uri> {
        val incoming = uk.ccez.keys.Incoming.recent(ctx)
        if (!allowed(ctx)) return incoming
        val since = System.currentTimeMillis() / 1000 - 24 * 3600
        return incoming + runCatching {
            ctx.contentResolver.query(
                MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                arrayOf(MediaStore.Images.Media._ID),
                "${MediaStore.Images.Media.RELATIVE_PATH} LIKE ? AND ${MediaStore.Images.Media.DATE_ADDED} > ?",
                arrayOf("%Screenshots%", since.toString()),
                "${MediaStore.Images.Media.DATE_ADDED} DESC",
            )?.use { c ->
                val out = mutableListOf<Uri>()
                while (c.moveToNext() && out.size < n) out += ContentUris.withAppendedId(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, c.getLong(0))
                out
            }.orEmpty()
        }.getOrDefault(emptyList())
    }

    /** The newest screenshot of the last day, and when it was taken (ms). */
    fun newest(ctx: Context): Pair<Uri, Long>? {
        if (!allowed(ctx)) return null
        val since = System.currentTimeMillis() / 1000 - 24 * 3600
        return runCatching {
            ctx.contentResolver.query(
                MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                arrayOf(MediaStore.Images.Media._ID, MediaStore.Images.Media.DATE_ADDED),
                "${MediaStore.Images.Media.RELATIVE_PATH} LIKE ? AND ${MediaStore.Images.Media.DATE_ADDED} > ?",
                arrayOf("%Screenshots%", since.toString()),
                "${MediaStore.Images.Media.DATE_ADDED} DESC",
            )?.use { c -> if (c.moveToFirst()) ContentUris.withAppendedId(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, c.getLong(0)) to c.getLong(1) * 1000 else null }
        }.getOrNull()
    }

    /** The picture big enough to fill the keyboard. */
    fun large(ctx: Context, uri: Uri): Bitmap? = preview(ctx, uri, 1440, 2560)

    fun thumb(ctx: Context, uri: Uri): Bitmap? = preview(ctx, uri, 240, 480)

    private fun preview(ctx: Context, uri: Uri, width: Int, height: Int): Bitmap? = runCatching {
        val resolver = ctx.contentResolver
        if (Build.VERSION.SDK_INT >= 29) return@runCatching resolver.loadThumbnail(uri, Size(width, height), null)
        // Shared images also arrive on Android 8 and 9. Decode only the pixels the panel needs.
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        fun decode() = resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) }
        decode()
        if (options.outWidth <= 0 || options.outHeight <= 0) return@runCatching null
        options.inJustDecodeBounds = false
        val scale = maxOf(options.outWidth / width, options.outHeight / height, 1)
        options.inSampleSize = Integer.highestOneBit(scale)
        decode()
    }.getOrNull()

    /** Hand over the real format. Samsung screenshots, for instance, can be JPEG. */
    internal fun send(ctx: Context, ic: InputConnection, editor: EditorInfo, uri: Uri): ImageDelivery {
        val dir = File(ctx.cacheDir, "shots").apply { mkdirs() }
        // The first thumbnail can be our own last clipboard URI. Keep it and
        // any earlier attachments an app is still reading through the copy.
        val part = File.createTempFile("picture-", ".part", dir)
        val file: File
        val type: String
        try {
            val input = ctx.contentResolver.openInputStream(uri) ?: return ImageDelivery.FAILED
            input.use { i -> part.outputStream().use { i.copyTo(it) } }
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeFile(part.path, bounds)
            type = bounds.outMimeType ?: return ImageDelivery.FAILED
            val ext = android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(type)
                ?: return ImageDelivery.FAILED
            file = File(dir, "${part.nameWithoutExtension}.$ext")
            if (!part.renameTo(file)) return ImageDelivery.FAILED
        } finally {
            part.delete()
        }
        val cutoff = System.currentTimeMillis() - 86_400_000L
        dir.listFiles()?.filter { it.lastModified() < cutoff }?.forEach { it.delete() }
        val mine = FileProvider.getUriForFile(ctx, "uk.ccez.keys.files", file)
        val types = EditorInfoCompat.getContentMimeTypes(editor)
        val accepts = types.any { ClipDescription.compareMimeTypes(type, it) }
        // ChatGPT can accept Paste even when the editor lists no image types.
        // Don't request a paste in arbitrary text fields: some insert a URI.
        val tryPaste = editor.packageName == "com.openai.chatgpt" || types.any { it.startsWith("image/") }
        return deliverImage(accepts, tryPaste, commit = {
            val info = InputContentInfoCompat(mine, ClipDescription("picture", arrayOf(type)), null)
            InputConnectionCompat.commitContent(ic, editor, info, InputConnectionCompat.INPUT_CONTENT_GRANT_READ_URI_PERMISSION, null)
        }, copy = {
            val clipboard = checkNotNull(ctx.getSystemService(ClipboardManager::class.java))
            clipboard.setPrimaryClip(ClipData.newUri(ctx.contentResolver, "picture", mine))
            clipboard.primaryClip?.getItemAt(0)?.uri == mine
        }, paste = { ic.performContextMenuAction(android.R.id.paste) })
    }
}

internal enum class ImageDelivery { INSERTED, PASTE_REQUESTED, COPIED, FAILED }

/** A context-menu action acknowledges dispatch. The editor decides what to insert. */
internal fun deliverImage(
    accepts: Boolean, tryPaste: Boolean,
    commit: () -> Boolean, copy: () -> Boolean, paste: () -> Boolean,
): ImageDelivery {
    if (accepts && runCatching(commit).getOrDefault(false)) return ImageDelivery.INSERTED
    if (!runCatching(copy).getOrDefault(false)) return ImageDelivery.FAILED
    if (tryPaste && runCatching(paste).getOrDefault(false)) return ImageDelivery.PASTE_REQUESTED
    return ImageDelivery.COPIED
}
