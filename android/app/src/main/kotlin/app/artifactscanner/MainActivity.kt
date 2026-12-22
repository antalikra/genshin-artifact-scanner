package app.artifactscanner

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.View
import android.widget.Button
import android.widget.TextView

class MainActivity : Activity() {
    private val main = Handler(Looper.getMainLooper())
    private lateinit var status: TextView
    private lateinit var details: TextView
    private lateinit var toggle: Button
    private lateinit var share: Button
    private lateinit var optimizer: Button

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.main)
        status = findViewById(R.id.status)
        details = findViewById(R.id.details)
        toggle = findViewById(R.id.toggle)
        share = findViewById(R.id.share)
        optimizer = findViewById(R.id.optimizer)

        toggle.setOnClickListener { if (ScanService.running) stop() else requestStart() }
        share.setOnClickListener { shareExport() }
        optimizer.setOnClickListener {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(getString(R.string.optimizer_url))))
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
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
            if (ScanService.saved != null) appendLine(getString(R.string.saved))
            if (current != null && current.unknown > 0) {
                appendLine(getString(R.string.unknown_items, current.unknown))
            }
            // Counters only, no account data: enough to tell where a scan got stuck.
            if (current != null && !current.ready) append(current.raw)
        })
        toggle.update(getString(if (ScanService.running) R.string.stop else R.string.start))
        val done = if (ScanService.saved != null) View.VISIBLE else View.GONE
        share.visibility = done
        optimizer.visibility = done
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

    private fun shareExport() {
        val send = Intent(Intent.ACTION_SEND)
            .setType("application/json")
            .putExtra(Intent.EXTRA_STREAM, ScanService.saved ?: return)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        startActivity(Intent.createChooser(send, null))
    }

    private companion object {
        const val REQUEST_VPN = 1
    }
}
