package dev.glean.app

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import android.webkit.WebView
import java.io.File
import java.io.FileOutputStream
import java.util.UUID
import java.util.concurrent.ConcurrentLinkedQueue

class MainActivity : TauriActivity() {

    private val queuedShares = ConcurrentLinkedQueue<String>()
    private var boundWebView: WebView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        intent?.let { handleShareIntent(it) }
        val content = findViewById<android.view.View>(android.R.id.content)
        ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            v.setPadding(bars.left, bars.top, bars.right, maxOf(bars.bottom, ime.bottom))
            insets
        }
    }

    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        boundWebView = webView
        flushQueuedShares()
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
        queuedShares.add(localPath)
        flushQueuedShares()
    }

    private fun flushQueuedShares() {
        val webView = boundWebView ?: return
        while (true) {
            val sharedName = queuedShares.poll() ?: break
            val escaped = org.json.JSONObject.quote(sharedName)
            webView.post {
                webView.evaluateJavascript(
                    "window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke('submit_shared_file', { sharedName: $escaped }).then(() => window.dispatchEvent(new CustomEvent('glean:shared-file')));",
                    null
                )
            }
        }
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
        dest.name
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
