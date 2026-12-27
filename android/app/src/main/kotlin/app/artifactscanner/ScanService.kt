package app.artifactscanner

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Uri
import android.net.VpnService
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import java.io.IOException
import java.net.Inet4Address
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.concurrent.thread

/**
 * A VPN that leads nowhere: only the game is routed into it, and the Rust core
 * passes its traffic on to the real network while reading the inventory.
 */
class ScanService : VpnService() {
    private val main = Handler(Looper.getMainLooper())
    private var notified = ""
    private var lastCounts = emptyList<Int>()
    private var stableTicks = 0

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action != ACTION_START) {
            finish()
            return START_NOT_STICKY
        }
        notifications().createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.app_name), NotificationManager.IMPORTANCE_LOW)
        )
        // A channel of its own: only high importance pops up over the game.
        notifications().createNotificationChannel(
            NotificationChannel(RESULT_CHANNEL, getString(R.string.saved_title), NotificationManager.IMPORTANCE_HIGH)
        )
        notifications().cancel(RESULT)
        val notification = notification(getString(R.string.status_waiting))
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SYSTEM_EXEMPTED)
        } else {
            startForeground(NOTIFICATION, notification)
        }
        if (!running) start()
        return START_NOT_STICKY
    }

    private fun start() {
        running = true
        error = null
        saved = null
        stableTicks = 0
        thread(name = "scan-start") {
            val failure = try {
                val tunnel = openTunnel()
                if (tunnel == null) getString(R.string.error_vpn) else Native.start(tunnel.detachFd())
            } catch (e: Exception) {
                e.message ?: e.toString()
            }
            main.post {
                if (failure != null) {
                    error = failure
                    finish()
                } else if (running) {
                    main.post(watch)
                } else {
                    Native.stop() // stopped while starting
                }
            }
        }
    }

    private fun openTunnel() = Builder().run {
        setSession(getString(R.string.app_name))
        setMtu(1500)
        addAddress("10.111.0.2", 32)
        addRoute("0.0.0.0", 0)
        dnsServers().forEach(::addDnsServer)
        setMetered(false)
        val games = installedGames(this@ScanService)
        if (games.isEmpty()) throw IOException(getString(R.string.error_no_game))
        games.forEach(::addAllowedApplication)
        establish()
    }

    private fun dnsServers(): List<String> {
        val connectivity = getSystemService(ConnectivityManager::class.java)
        val current = connectivity.getLinkProperties(connectivity.activeNetwork)?.dnsServers.orEmpty()
            .filterIsInstance<Inet4Address>()
            .mapNotNull { it.hostAddress }
        return current.ifEmpty { listOf("1.1.1.1", "8.8.8.8") }
    }

    private val watch = object : Runnable {
        override fun run() {
            if (!running) return
            val status = Status.current()
            if (status != null) {
                // The lists arrive one after another: save once they stop changing.
                val counts = listOf(status.artifacts, status.weapons, status.characters)
                stableTicks = if (status.ready && counts == lastCounts) stableTicks + 1 else 0
                lastCounts = counts
                if (stableTicks >= STABLE_TICKS && saved == null && error == null) save(status)
                val text = describe(this@ScanService, status)
                if (text != notified) {
                    notified = text
                    notifications().notify(NOTIFICATION, notification(text))
                }
            }
            main.postDelayed(this, TICK_MS)
        }
    }

    private fun save(status: Status) {
        try {
            val export = saveExport(this)
            saved = export
            notifications().notify(RESULT, resultNotification(describe(this, status), export))
        } catch (e: IOException) {
            error = getString(R.string.error_save, e.message)
        }
    }

    private fun finish() {
        running = false
        main.removeCallbacks(watch)
        Native.stop()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    /** The user turned the VPN off in the system settings, or started another one. */
    override fun onRevoke() = finish()

    override fun onDestroy() {
        if (running) finish()
        super.onDestroy()
    }

    private fun notifications() = getSystemService(NotificationManager::class.java)

    private fun notification(text: String): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE
        )
        val stop = PendingIntent.getService(
            this, 1, Intent(this, ScanService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE
        )
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_scan)
            .setContentTitle(getString(R.string.app_name))
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .addAction(Notification.Action.Builder(null, getString(R.string.stop), stop).build())
            .build()
    }

    /** Pops up over the game and stays after the scan is stopped. */
    private fun resultNotification(counts: String, export: Export): Notification {
        val text = getString(R.string.saved, export.name) + "\n" + counts
        fun activity(code: Int, action: String?) = PendingIntent.getActivity(
            this, code,
            // The address travels with the button: the app may be long closed when it is tapped.
            Intent(this, MainActivity::class.java).setAction(action).setData(export.uri),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        fun button(label: Int, code: Int, action: String) =
            Notification.Action.Builder(null, getString(label), activity(code, action)).build()
        return Notification.Builder(this, RESULT_CHANNEL)
            .setSmallIcon(R.drawable.ic_scan)
            .setContentTitle(getString(R.string.saved_title))
            .setContentText(getString(R.string.saved, export.name))
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setContentIntent(activity(2, null))
            .setAutoCancel(true)
            .addAction(button(R.string.open_folder, 3, MainActivity.ACTION_OPEN_FOLDER))
            .addAction(button(R.string.share, 4, MainActivity.ACTION_SHARE))
            .build()
    }

    /** The file in Downloads. The system may have changed the name, so it is read back. */
    class Export(val uri: Uri, val name: String)

    companion object {
        const val ACTION_START = "start"
        const val ACTION_STOP = "stop"
        private const val CHANNEL = "scan"
        private const val NOTIFICATION = 1
        private const val RESULT_CHANNEL = "result"
        private const val RESULT = 2
        private const val TICK_MS = 500L
        private const val STABLE_TICKS = 6

        /** Global, Chinese and Chinese store versions. Keep in step with the manifest's queries. */
        private val GAMES = listOf(
            "com.miHoYo.GenshinImpact",
            "com.miHoYo.Yuanshen",
            "com.miHoYo.ys.bilibili",
            "com.miHoYo.ys.mi",
        )

        // Written on the main thread, read by the activity.
        var running = false
            private set
        var error: String? = null
            private set
        var saved: Export? = null
            private set

        fun installedGames(context: Context) =
            GAMES.filter { context.packageManager.getLaunchIntentForPackage(it) != null }

        fun describe(context: Context, status: Status): String = when {
            status.ready -> context.getString(
                R.string.status_ready, status.artifacts, status.weapons, status.characters
            )
            status.trouble?.startsWith("unknown_key") == true -> context.getString(R.string.trouble_key)
            status.trouble != null -> context.getString(R.string.trouble_login, status.trouble)
            status.hasExport -> context.getString(R.string.status_items, status.artifacts)
            status.messages > 0 -> context.getString(R.string.status_login)
            status.packets > 0 -> context.getString(R.string.status_server)
            status.connections > 0 -> context.getString(R.string.status_game)
            else -> context.getString(R.string.status_waiting)
        }

        /** Writes the export to Downloads. */
        private fun saveExport(context: Context): Export {
            val json = Native.export() ?: throw IOException("empty export")
            val time = SimpleDateFormat("yyyy-MM-dd_HH-mm", Locale.ROOT).format(Date())
            val wanted = "genshin_$time.json"
            val resolver = context.contentResolver
            val uri = resolver.insert(
                MediaStore.Downloads.EXTERNAL_CONTENT_URI,
                ContentValues().apply {
                    put(MediaStore.Downloads.DISPLAY_NAME, wanted)
                    put(MediaStore.Downloads.MIME_TYPE, "application/json")
                },
            ) ?: throw IOException("Downloads is not available")
            val out = resolver.openOutputStream(uri) ?: throw IOException("Downloads is not writable")
            out.use { it.write(json.toByteArray()) }
            val name = resolver.query(uri, arrayOf(MediaStore.Downloads.DISPLAY_NAME), null, null, null)
                ?.use { if (it.moveToFirst()) it.getString(0) else null }
            return Export(uri, name ?: wanted)
        }
    }
}
