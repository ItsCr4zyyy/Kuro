package app.kuro.sync

import android.content.Context
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings as SystemSettings
import app.kuro.KuroApp
import app.kuro.core.KuroException
import app.kuro.core.Provider
import app.kuro.core.SyncHost
import app.kuro.core.SyncLocal
import app.kuro.core.SyncPeer
import app.kuro.core.SyncResult
import app.kuro.data.TokenVault
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * Synchronizace s Kuro na počítači v domácí síti (logika v Rust core).
 *
 * Telefon jen odpovídá: dokud je aplikace vidět a je s čím synchronizovat,
 * poslouchá v síti a počítač si ho najde sám. Na pozadí neběží nic.
 */
class SyncManager(private val app: KuroApp) : SyncHost {
    private val main = Handler(Looper.getMainLooper())
    private var multicast: WifiManager.MulticastLock? = null
    private var foreground = false
    private var running = false

    private val _peers = MutableStateFlow(loadPeers())
    val peers: StateFlow<List<SyncPeer>> = _peers

    /** Zvýší se po každé synchronizaci, která něco změnila (obrazovky se načtou znovu). */
    private val _version = MutableStateFlow(0)
    val version: StateFlow<Int> = _version

    /** Poslední výsledek pro nastavení ("Synchronizováno s …"). */
    private val _status = MutableStateFlow<String?>(null)
    val status: StateFlow<String?> = _status

    /** Uživatel čeká na přihlášení z počítače. */
    private val _wantLogin = MutableStateFlow(false)
    val wantLogin: StateFlow<Boolean> = _wantLogin

    /** Zpráva pro přihlašovací obrazovku (např. počítač není přihlášený). */
    private val _loginMessage = MutableStateFlow<String?>(null)
    val loginMessage: StateFlow<String?> = _loginMessage

    /** Aplikace je vidět / není (počítá KuroApp přes aktivity). */
    fun setForeground(on: Boolean) {
        foreground = on
        update()
    }

    private fun update() {
        val should = foreground && _peers.value.isNotEmpty()
        if (should == running) return
        if (should) start() else stop()
    }

    private fun start() {
        try {
            // Některé Wi-Fi čipy bez zámku zahazují dotazy poslané všem (broadcast).
            val wifi = app.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            multicast = wifi?.createMulticastLock("kuro-sync")?.apply {
                setReferenceCounted(false)
                acquire()
            }
            app.core.syncServeStart(this)
            running = true
        } catch (e: KuroException) {
            releaseLock()
            _status.value = "Synchronizace nejde spustit: ${e.message}"
        }
    }

    private fun stop() {
        app.core.syncServeStop()
        releaseLock()
        running = false
    }

    private fun releaseLock() {
        runCatching { multicast?.release() }
        multicast = null
    }

    private fun loadPeers(): List<SyncPeer> = runCatching { app.core.syncPeers() }.getOrDefault(emptyList())

    fun refreshPeers() {
        _peers.value = loadPeers()
        update()
    }

    /** Text z QR kódu nebo opsaný kód. Vyhodí KuroException, když je neplatný. */
    fun pair(text: String): SyncPeer {
        val peer = app.core.syncPairAccept(text)
        _status.value = "Spárováno s ${peer.name}. Synchronizace proběhne, jakmile tě počítač najde (do půl minuty)."
        refreshPeers()
        return peer
    }

    fun unpair(id: String) {
        runCatching { app.core.syncUnpair(id) }
        _status.value = null
        refreshPeers()
    }

    /** Adresa telefonu v síti (k ručnímu zadání na počítači). */
    fun addresses(): List<String> = runCatching { app.core.syncLocalAddresses() }.getOrDefault(emptyList())

    fun requestLogin(on: Boolean) {
        _loginMessage.value = null
        _wantLogin.value = on
    }

    /* ------------------------- SyncHost (volá Rust z vlákna) ------------------------- */

    override fun localState(): SyncLocal = SyncLocal(
        name = deviceName(),
        settings = app.settings.toSync(),
        settingsAt = app.settings.contentAt,
        wantLogin = _wantLogin.value && !app.core.isWebshareLoggedIn(),
    )

    override fun onSynced(result: SyncResult) {
        main.post { apply(result) }
    }

    override fun onError(message: String) {
        main.post { _status.value = "Synchronizace se nepovedla: $message" }
    }

    private fun apply(r: SyncResult) {
        r.settings?.let { app.settings.applySync(it, r.settingsAt) }
        val login = r.login
        if (login != null) {
            app.vault.save(TokenVault.WEBSHARE, login)
            app.core.setWebshareToken(login)
            // Kdo se přihlásí, chce Webshare používat.
            app.settings.disabledProviders = app.settings.disabledProviders - Provider.WEBSHARE
            app.core.setDisabledProviders(app.settings.disabledProviders.toList())
        }
        if (_wantLogin.value) {
            _wantLogin.value = false
            if (login == null && !app.core.isWebshareLoggedIn()) {
                _loginMessage.value = "Počítač není přihlášený k Webshare. Přihlas se tam, nebo tady jménem a heslem."
            }
        }
        val what = buildList {
            if (r.watchlist > 0u) add(count(r.watchlist, "oblíbený", "oblíbené", "oblíbených"))
            if (r.watchlistRemoved > 0u) {
                add(count(r.watchlistRemoved, "odebraný z oblíbených", "odebrané z oblíbených", "odebraných z oblíbených"))
            }
            if (r.progress > 0u) add(count(r.progress, "pozice", "pozice", "pozic"))
            if (login != null) add("přihlášení k Webshare")
        }
        _status.value = if (what.isEmpty()) "Synchronizováno s ${r.peerName} (nic nového)."
        else "Synchronizováno s ${r.peerName}: nově ${what.joinToString(", ")}."
        _peers.value = loadPeers()
        _version.value += 1
    }

    /** "1 pozice", "3 pozice", "5 pozic". */
    private fun count(n: UInt, one: String, few: String, many: String): String =
        "$n " + when (n) {
            1u -> one
            in 2u..4u -> few
            else -> many
        }

    private fun deviceName(): String =
        runCatching { SystemSettings.Global.getString(app.contentResolver, SystemSettings.Global.DEVICE_NAME) }.getOrNull()
            ?.takeIf { it.isNotBlank() }
            ?: "${Build.MANUFACTURER.replaceFirstChar { it.uppercase() }} ${Build.MODEL}"
}
