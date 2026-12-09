package app.kuro.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.kuro.core.KuroException
import app.kuro.kuroApp
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions

/** Nastavení → Počítač: párování a synchronizace s Kuro na počítači. */
@Composable
fun SyncSection() {
    val sync = kuroApp().sync
    val peers by sync.peers.collectAsState()
    val status by sync.status.collectAsState()
    var error by remember { mutableStateOf<String?>(null) }
    var typing by remember { mutableStateOf(false) }

    fun pair(text: String) {
        error = try {
            sync.pair(text)
            null
        } catch (e: KuroException) {
            e.message ?: "Neplatný kód."
        }
    }

    val scan = androidx.activity.compose.rememberLauncherForActivityResult(ScanContract()) { result ->
        result.contents?.let { pair(it) }
    }

    Group("Počítač") {
        Text(
            "Spáruj Kuro na počítači a oblíbené, rozkoukané (i s pozicí) a zobrazení obsahu se budou " +
                "synchronizovat samy, když je Kuro otevřené na obou zařízeních ve stejné Wi-Fi. " +
                "Data jdou šifrovaně přímo mezi nimi, ne přes internet. Když se zapomeneš synchronizovat " +
                "a díváš se na obou, zůstane to, co je dál.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        peers.forEach { p ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(p.name, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold)
                    Text(
                        ago(p.lastSync),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                TextButton(onClick = { sync.unpair(p.id) }) { Text("Odebrat") }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(onClick = {
                error = null
                scan.launch(
                    ScanOptions()
                        .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                        .setPrompt("Naskenuj QR kód z Kuro na počítači (Nastavení → Telefon a počítače)")
                        .setBeepEnabled(false)
                        .setOrientationLocked(false),
                )
            }) { Text(if (peers.isEmpty()) "Spárovat s počítačem" else "Spárovat další") }
            OutlinedButton(onClick = {
                error = null
                typing = true
            }) { Text("Zadat kód") }
        }
        if (peers.isEmpty()) {
            Text(
                "Na počítači: Kuro → Nastavení → Telefon a počítače → Spárovat zařízení. Ukáže QR kód.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        } else {
            val addr = remember(peers) { sync.addresses().joinToString(", ") }
            if (addr.isNotEmpty()) {
                Text(
                    "Adresa telefonu: $addr (zadej ji na počítači, kdyby se telefon nenašel sám).",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        (error ?: status)?.let {
            Text(
                it,
                style = MaterialTheme.typography.bodySmall,
                color = if (error != null) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }

    if (typing) {
        var code by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { typing = false },
            title = { Text("Kód z počítače") },
            text = {
                OutlinedTextField(
                    value = code,
                    onValueChange = { code = it.uppercase() },
                    label = { Text("Např. ABCD-EFGH-…") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false),
                    modifier = Modifier.fillMaxWidth(),
                )
            },
            confirmButton = {
                TextButton(enabled = code.isNotBlank(), onClick = {
                    pair(code)
                    typing = false
                }) { Text("Spárovat") }
            },
            dismissButton = { TextButton(onClick = { typing = false }) { Text("Zrušit") } },
        )
    }
}

private fun ago(ms: Long): String {
    if (ms <= 0) return "Ještě nesynchronizováno"
    val secs = ((System.currentTimeMillis() - ms) / 1000).coerceAtLeast(0)
    return when {
        secs < 60 -> "Synchronizováno před chvílí"
        secs < 3600 -> "Synchronizováno před ${secs / 60} min"
        secs < 86400 -> "Synchronizováno před ${secs / 3600} h"
        else -> (secs / 86400).let { d -> "Synchronizováno před $d ${if (d == 1L) "dnem" else "dny"}" }
    }
}
