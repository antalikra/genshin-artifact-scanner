package app.artifactscanner

import org.json.JSONObject

/** The Rust core, see core/src/android.rs. */
object Native {
    init {
        System.loadLibrary("scanner_core")
    }

    /** Takes ownership of [fd]. Returns an error message, or null on success. */
    @JvmStatic external fun start(fd: Int): String?

    /** Closes the VPN interface; [status] and [export] keep the last results. */
    @JvmStatic external fun stop()

    @JvmStatic external fun status(): String?

    @JvmStatic external fun export(): String?
}

class Status(json: String) {
    val raw = json
    private val data = JSONObject(json)

    val ready = data.getBoolean("ready")
    val hasExport = data.getBoolean("has_export")
    val artifacts = data.getInt("artifacts")
    val weapons = data.getInt("weapons")
    val characters = data.getInt("characters")
    val unknown = data.getInt("unknown")
    val connections = data.getLong("tcp") + data.getLong("udp")
    val packets = data.getLong("packets")
    val messages = data.getLong("messages")
    val trouble: String? = if (data.isNull("trouble")) null else data.getString("trouble")

    companion object {
        fun current(): Status? = Native.status()?.let(::Status)
    }
}
