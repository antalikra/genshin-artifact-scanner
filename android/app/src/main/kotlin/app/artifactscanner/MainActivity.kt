package app.artifactscanner

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import android.view.View
import android.widget.Button
import android.widget.TextView

class MainActivity : Activity() {
    private val main = Handler(Looper.getMainLooper())
    private lateinit var status: TextView
    private lateinit var details: TextView
    private lateinit var toggle: Button
    private lateinit var folder: Button
    private lateinit var share: Button
    private lateinit var optimizer: Button

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.main)
        status = findViewById(R.id.status)
        details = findViewById(R.id.details)
        toggle = findViewById(R.id.toggle)
        folder = findViewById(R.id.open_folder)
        share = findViewById(R.id.share)
        optimizer = findViewById(R.id.optimizer)

        toggle.setOnClickListener { if (ScanService.running) stop() else requestStart() }
        folder.setOnClickListener { openFolder() }
        share.setOnClickListener { shareExport(ScanService.saved?.uri) }
        optimizer.setOnClickListener {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(getString(R.string.optimizer_url))))
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
        if (savedInstanceState == null) handle(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    /** The buttons of the "file is ready" notification. */
    private fun handle(intent: Intent) {
        when (intent.action) {
            ACTION_OPEN_FOLDER -> openFolder()
            ACTION_SHARE -> shareExport(intent.data)
            else -> return
        }
        announced = ScanService.saved // the notification has already told where the file is
    }

    override fun onStart() {
        super.onStart()
        main.post(refresh)
    }

    override fun onStop() {
        main.removeCallbacks(refresh)
        super.onStop()
    }

    private val refresh = object : Runnable {
        override fun run() {
            show()
            main.postDelayed(this, 500)
        }
    }

    private fun show() {
        val current = if (ScanService.running || ScanService.saved != null) Status.current() else null
        status.update(ScanService.error ?: when {
            ScanService.installedGames(this).isEmpty() -> getString(R.string.error_no_game)
            current == null && ScanService.running -> getString(R.string.status_waiting)
            current == null -> getString(R.string.status_idle)
            else -> ScanService.describe(this, current)
        })
        details.update(buildString {
            ScanService.saved?.let { appendLine(getString(R.string.saved, it.name)) }
            if (current != null && current.unknown > 0) {
                appendLine(getString(R.string.unknown_items, current.unknown))
            }
            // Counters only, no account data: enough to tell where a scan got stuck.
            if (current != null && !current.ready) append(current.raw)
        })
        toggle.update(getString(if (ScanService.running) R.string.stop else R.string.start))
        val done = if (ScanService.saved != null) View.VISIBLE else View.GONE
        folder.visibility = done
        share.visibility = done
        optimizer.visibility = done
        ScanService.saved?.let(::announce)
    }

    /** Tells once per scan where the file is, with a button that goes there. */
    private fun announce(export: ScanService.Export) {
        if (export === announced) return
        announced = export
        AlertDialog.Builder(this)
            .setTitle(R.string.saved_title)
            .setMessage(getString(R.string.saved, export.name))
            .setPositiveButton(R.string.open_folder) { _, _ -> openFolder() }
            .setNeutralButton(R.string.share) { _, _ -> shareExport(export.uri) }
            .setNegativeButton(android.R.string.ok, null)
            .show()
    }

    /** Screen readers announce every assignment, even of the same text. */
    private fun TextView.update(value: String) {
        if (text.toString() != value) text = value
    }

    private fun requestStart() {
        val consent = VpnService.prepare(this)
        if (consent == null) start() else startActivityForResult(consent, REQUEST_VPN)
    }

    @Deprecated("The replacement needs AndroidX")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode == REQUEST_VPN && resultCode == RESULT_OK) start()
    }

    private fun start() {
        startForegroundService(Intent(this, ScanService::class.java).setAction(ScanService.ACTION_START))
        // Give the tunnel a moment, so the game's first connection goes through it.
        main.postDelayed(::launchGame, 1500)
    }

    private fun launchGame() {
        if (!ScanService.running) return
        val game = ScanService.installedGames(this).firstOrNull() ?: return
        packageManager.getLaunchIntentForPackage(game)?.let(::startActivity)
    }

    private fun stop() {
        startService(Intent(this, ScanService::class.java).setAction(ScanService.ACTION_STOP))
    }

    /** The Downloads folder in the phone's file manager; phones without one get the list of downloads. */
    private fun openFolder() {
        val downloads = DocumentsContract.buildDocumentUri(
            "com.android.externalstorage.documents", "primary:" + Environment.DIRECTORY_DOWNLOADS
        )
        val ways = listOf(
            Intent(Intent.ACTION_VIEW).setDataAndType(downloads, DocumentsContract.Document.MIME_TYPE_DIR),
            Intent(DownloadManager.ACTION_VIEW_DOWNLOADS),
        )
        for (way in ways) {
            try {
                return startActivity(way)
            } catch (_: ActivityNotFoundException) {
                // this phone cannot do it that way: try the next one
            } catch (_: SecurityException) {
                // its file manager is closed to other apps
            }
        }
    }

    private fun shareExport(uri: Uri?) {
        val send = Intent(Intent.ACTION_SEND)
            .setType("application/json")
            .putExtra(Intent.EXTRA_STREAM, uri ?: return)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        startActivity(Intent.createChooser(send, null))
    }

    companion object {
        const val ACTION_OPEN_FOLDER = "open_folder"
        const val ACTION_SHARE = "share"
        private const val REQUEST_VPN = 1

        /** The export the user has been told about; outlives a turned screen. */
        private var announced: ScanService.Export? = null
    }
}
