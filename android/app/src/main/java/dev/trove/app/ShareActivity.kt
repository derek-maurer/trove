package dev.trove.app

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.InsertDriveFile
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.launch

class ShareActivity : ComponentActivity() {
    private val repo by lazy { TroveRepository(this) }

    private var staged by mutableStateOf<List<StagedShare>?>(null)
    private var error by mutableStateOf<String?>(null)
    private var saving by mutableStateOf(false)
    private var syncing by mutableStateOf(false)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val uris = extractUris(intent)
        val sharedText = extractText(intent)
        val subject = intent?.getStringExtra(Intent.EXTRA_SUBJECT)
        if (uris.isEmpty() && sharedText == null) {
            finish()
            return
        }
        lifecycleScope.launch {
            try {
                val items = mutableListOf<StagedShare>()
                sharedText?.let { text -> repo.stageSharedText(text, subject)?.let(items::add) }
                if (uris.isNotEmpty()) items.addAll(repo.stageSharedUris(uris))
                staged = items
            } catch (e: Exception) {
                error = e.message ?: "Could not read the shared item"
            }
        }
        setContent {
            TroveTheme {
                ShareSheetScreen(
                    staged = staged,
                    error = error,
                    saving = saving,
                    syncing = syncing,
                    onSave = ::saveShared,
                    onCancel = { finish() },
                )
            }
        }
    }

    private fun saveShared() {
        if (saving) return
        saving = true
        error = null
        lifecycleScope.launch {
            try {
                val vault = repo.openExisting()
                    ?: error("Open Trove and pair with your Hub once before saving shared items.")
                val imported = repo.importStaged(vault, staged.orEmpty())
                if (repo.hubUrl() != null) {
                    syncing = true
                    try {
                        repo.sync()
                    } catch (_: Exception) {
                        // Saved locally; Trove retries Hub sync when the app opens.
                    }
                    syncing = false
                }
                try {
                    repo.lanAnnounceFiles(imported.map { it.contentHash })
                } catch (_: Exception) {
                }
                openTrove()
            } catch (e: Exception) {
                error = e.message ?: "Could not save to Trove"
            } finally {
                saving = false
                syncing = false
            }
        }
    }

    private fun openTrove() {
        startActivity(
            Intent(this, MainActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            },
        )
        finish()
    }

    private fun extractText(intent: Intent?): String? {
        if (intent == null) return null
        val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()
            ?: intent.clipData?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.let { item ->
                item.text?.toString() ?: item.coerceToText(this)?.toString()
            }
        return text?.trim()?.takeIf { it.isNotEmpty() }
    }

    private fun extractUris(intent: Intent?): List<Uri> {
        if (intent == null) return emptyList()
        val list = mutableListOf<Uri>()
        when (intent.action) {
            Intent.ACTION_SEND -> {
                intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)?.let(list::add)
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)?.let(list::addAll)
            }
        }
        if (list.isEmpty()) {
            val clip = intent.clipData
            if (clip != null) {
                for (i in 0 until clip.itemCount) clip.getItemAt(i).uri?.let(list::add)
            }
        }
        if (list.isEmpty()) {
            intent.data?.let(list::add)
        }
        return list
    }
}

@Composable
private fun ShareSheetScreen(
    staged: List<StagedShare>?,
    error: String?,
    saving: Boolean,
    syncing: Boolean,
    onSave: () -> Unit,
    onCancel: () -> Unit,
) {
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color(0xA615100C))
            .navigationBarsPadding(),
        contentAlignment = Alignment.BottomCenter,
    ) {
        Surface(
            shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
            color = TroveCard,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 18.dp)
                    .padding(top = 10.dp, bottom = 20.dp),
            ) {
                Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                    Surface(shape = RoundedCornerShape(3.dp), color = TroveLine, modifier = Modifier.width(34.dp).height(4.dp)) {}
                }
                Spacer(Modifier.height(14.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Image(
                        painter = painterResource(R.mipmap.ic_launcher),
                        contentDescription = null,
                        modifier = Modifier.size(38.dp).clip(RoundedCornerShape(10.dp)),
                    )
                    Spacer(Modifier.width(10.dp))
                    Column(Modifier.weight(1f)) {
                        Text("Save to Trove", style = MaterialTheme.typography.titleLarge, color = TroveInk)
                        Text(
                            if (staged == null) "Reading shared item…" else "${staged.size} item${if (staged.size == 1) "" else "s"} from another app",
                            style = MaterialTheme.typography.bodySmall,
                            color = TroveMuted,
                        )
                    }
                }
                Spacer(Modifier.height(14.dp))

                if (staged != null) {
                    staged.take(4).forEach { item ->
                        Surface(
                            shape = RoundedCornerShape(14.dp),
                            color = TrovePaper,
                            modifier = Modifier.fillMaxWidth().padding(bottom = 6.dp),
                        ) {
                            Row(Modifier.padding(10.dp), verticalAlignment = Alignment.CenterVertically) {
                                Icon(
                                    when {
                                        item.text == null -> Icons.Outlined.InsertDriveFile
                                        item.isLink -> Icons.Outlined.Link
                                        else -> Icons.Outlined.Description
                                    },
                                    contentDescription = null,
                                    tint = TroveAmberDeep,
                                    modifier = Modifier.size(20.dp),
                                )
                                Spacer(Modifier.width(10.dp))
                                Column(Modifier.weight(1f)) {
                                    Text(item.name, style = MaterialTheme.typography.titleSmall, color = TroveInk, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(formatBytes(item.size.toULong()), style = MaterialTheme.typography.bodySmall, color = TroveMuted)
                                }
                            }
                        }
                    }
                    if (staged.size > 4) {
                        Text("+ ${staged.size - 4} more", style = MaterialTheme.typography.bodySmall, color = TroveMuted, modifier = Modifier.padding(horizontal = 4.dp))
                    }
                }

                if (error != null) {
                    Spacer(Modifier.height(8.dp))
                    Surface(shape = RoundedCornerShape(10.dp), color = TroveRoseSoft, modifier = Modifier.fillMaxWidth()) {
                        Text(error, color = Color(0xFF8E3B41), style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(10.dp))
                    }
                }

                Spacer(Modifier.height(12.dp))
                Button(
                    onClick = onSave,
                    enabled = staged != null && !saving && error == null,
                    modifier = Modifier.fillMaxWidth().height(50.dp),
                    shape = RoundedCornerShape(16.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = TroveAmber, contentColor = TroveInk),
                ) {
                    if (saving) {
                        CircularProgressIndicator(color = TroveInk, strokeWidth = 2.dp, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(10.dp))
                        Text(if (syncing) "Syncing…" else "Saving…", fontWeight = FontWeight.Bold)
                    } else {
                        Text("Save to Trove", fontWeight = FontWeight.Bold, fontSize = 15.sp)
                    }
                }
                TextButton(onClick = onCancel, enabled = !saving, modifier = Modifier.align(Alignment.CenterHorizontally)) {
                    Text("Cancel", color = TroveInk2, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}
