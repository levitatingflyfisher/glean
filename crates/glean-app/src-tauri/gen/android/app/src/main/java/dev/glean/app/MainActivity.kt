package dev.glean.app

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.io.File
import java.io.FileOutputStream
import java.util.UUID

class MainActivity : TauriActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        intent?.let { handleShareIntent(it) }
        // Tauri's template is edge-to-edge and, at targetSdk 35+,
        // adjustResize no longer shrinks the WebView when the soft keyboard
        // opens (tauri#10631) — transaction-entry forms would be typed into
        // blind. Pad the content view by the system-bar and IME insets so the
        // WebView is never under the status/nav bars and resizes for the
        // keyboard.
        val content = findViewById<android.view.View>(android.R.id.content)
        ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            v.setPadding(bars.left, bars.top, bars.right, maxOf(bars.bottom, ime.bottom))
            insets
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleShareIntent(intent)
    }

    private fun handleShareIntent(intent: Intent) {
        if (intent.action != Intent.ACTION_SEND) return
        val uri: Uri? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableExtra(Intent.EXTRA_STREAM)
        }
        uri ?: return
        val localPath = copyToCache(uri) ?: return
        File(cacheDir, "pending_share.txt").writeText(localPath)
    }

    private fun copyToCache(uri: Uri): String? = runCatching {
        // The display name comes from the sharing app and may be hostile
        // (`../../files/journal/...`, the "Dirty Stream" pattern). It is used
        // only to read an extension; the copy gets a fresh random name.
        val displayName = contentResolver.query(uri, null, null, null, null)?.use { cursor ->
            val col = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (col >= 0 && cursor.moveToFirst()) cursor.getString(col) else null
        }
        val ext = sharedFileExtension(contentResolver.getType(uri), displayName)
            ?: return@runCatching null // neither a CSV nor a PDF: refuse the share

        val destDir = File(cacheDir, "shared").also { it.mkdirs() }
        val dest = File(destDir, UUID.randomUUID().toString() + ext)

        contentResolver.openInputStream(uri)!!.use { input ->
            FileOutputStream(dest).use { output -> input.copyTo(output) }
        }
        dest.absolutePath
    }.getOrElse { e ->
        e.printStackTrace()
        null
    }
}

/** The extensions glean imports from a share. */
private val SHARED_EXTENSIONS = mapOf("text/csv" to ".csv", "application/pdf" to ".pdf")

/**
 * The extension for a shared file's cache copy: from its MIME type, or else
 * from its display name's extension checked against the allowed list. Null
 * means refuse the share.
 */
internal fun sharedFileExtension(mimeType: String?, displayName: String?): String? {
    SHARED_EXTENSIONS[mimeType?.lowercase()]?.let { return it }
    val ext = displayName?.substringAfterLast('.', "")?.lowercase() ?: return null
    return SHARED_EXTENSIONS.values.firstOrNull { it == ".$ext" }
}
