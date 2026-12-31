package dev.trove.app

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Devices
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.ExpandLess
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.InsertDriveFile
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material.icons.outlined.Movie
import androidx.compose.material.icons.outlined.OpenInNew
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.Sync
import androidx.compose.material.icons.outlined.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import uniffi.trove_ffi.Category
import uniffi.trove_ffi.FilePreference
import uniffi.trove_ffi.FileSummary
import uniffi.trove_ffi.coreVersion
import kotlin.math.max

// ───────────────────────────── root ─────────────────────────────

@Composable
fun TroveRoot(vm: TroveViewModel) {
    val ui by vm.ui.collectAsStateWithLifecycle()
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { vm.onAppForeground() }

    when {
        ui.loading -> LoadingScreen()
        ui.needsOnboarding -> OnboardingScreen(
            deviceName = vm.deviceName,
            pairing = ui.pairing,
            error = ui.pairingError,
            pairingSafetyCode = ui.pairingSafetyCode,
            onPair = vm::pair,
            onUseWithoutHub = vm::useWithoutHub,
            onClearError = vm::clearPairingError,
        )
        else -> MainScaffold(ui = ui, vm = vm)
    }
}

@Composable
private fun LoadingScreen() {
    Box(
        modifier = Modifier.fillMaxSize().background(TrovePaper).statusBarsPadding().navigationBarsPadding(),
        contentAlignment = Alignment.Center,
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Image(
                painter = painterResource(R.mipmap.ic_launcher),
                contentDescription = null,
                modifier = Modifier.size(64.dp).clip(RoundedCornerShape(18.dp)),
            )
            Spacer(Modifier.height(14.dp))
            Text("Trove", style = MaterialTheme.typography.headlineMedium, color = TroveInk)
            Spacer(Modifier.height(14.dp))
            CircularProgressIndicator(color = TroveAmber, strokeWidth = 3.dp, modifier = Modifier.size(26.dp))
        }
    }
}

@Composable
private fun OnboardingScreen(
    deviceName: String,
    pairing: Boolean,
    error: String?,
    pairingSafetyCode: String?,
    onPair: (String) -> Unit,
    onUseWithoutHub: () -> Unit,
    onClearError: () -> Unit,
) {
    var code by rememberSaveable { mutableStateOf("") }
    var scannerOpen by rememberSaveable { mutableStateOf(false) }
    val context = LocalContext.current
    var pendingPairCode by remember { mutableStateOf<String?>(null) }
    var localError by remember { mutableStateOf<String?>(null) }
    val permissionLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val pending = pendingPairCode
        pendingPairCode = null
        if (pending != null) {
            if (granted) {
                onPair(pending)
            } else {
                localError = "Local network permission is needed to pair with a nearby device. Allow Nearby devices in system settings."
            }
        }
    }
    val pairCode: (String) -> Unit = { value ->
        localError = null
        val needsPermission = value.trim().startsWith("trove-pair:v4:") &&
            Build.VERSION.SDK_INT >= 36 &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED
        if (needsPermission) {
            pendingPairCode = value
            permissionLauncher.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
        } else {
            onPair(value)
        }
    }

    Box(Modifier.fillMaxSize().background(TrovePaper)) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 22.dp, vertical = 22.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Image(
                    painter = painterResource(R.mipmap.ic_launcher),
                    contentDescription = null,
                    modifier = Modifier.size(50.dp).clip(RoundedCornerShape(14.dp)),
                )
                Spacer(Modifier.width(12.dp))
                Column {
                    Text("Trove", style = MaterialTheme.typography.headlineMedium, color = TroveInk)
                    Text("Your files, close by.", style = MaterialTheme.typography.bodySmall, color = TroveMuted)
                }
            }

            Spacer(Modifier.height(24.dp))
            Text("Pair with your Hub or a nearby device", style = MaterialTheme.typography.headlineLarge, color = TroveInk)
            Spacer(Modifier.height(8.dp))
            Text(
                "Hub: open Devices → Create pairing code. Nearby device (no Hub): open Devices → Pair nearby device. Scan the QR code or paste the code here; for a Hub code, approve “$deviceName” on the Hub.",
                style = MaterialTheme.typography.bodyMedium,
                color = TroveInk2,
            )

            Spacer(Modifier.height(16.dp))
            Card(
                shape = RoundedCornerShape(20.dp),
                colors = CardDefaults.cardColors(containerColor = TroveCard),
                elevation = CardDefaults.cardElevation(defaultElevation = 2.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(Modifier.padding(16.dp)) {
                    OutlinedButton(
                        onClick = { scannerOpen = true },
                        enabled = !pairing,
                        modifier = Modifier.fillMaxWidth().height(48.dp),
                        shape = RoundedCornerShape(14.dp),
                    ) {
                        Icon(Icons.Outlined.QrCodeScanner, contentDescription = null, tint = TroveInk, modifier = Modifier.size(19.dp))
                        Spacer(Modifier.width(8.dp))
                        Text("Scan QR code", color = TroveInk, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                    }
                    Spacer(Modifier.height(10.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Surface(shape = RoundedCornerShape(1.dp), color = TroveLine, modifier = Modifier.weight(1f).height(1.dp)) {}
                        Text("or paste the code", style = MaterialTheme.typography.labelSmall, color = TroveMuted, modifier = Modifier.padding(horizontal = 10.dp))
                        Surface(shape = RoundedCornerShape(1.dp), color = TroveLine, modifier = Modifier.weight(1f).height(1.dp)) {}
                    }
                    Spacer(Modifier.height(10.dp))
                    OutlinedTextField(
                        value = code,
                        onValueChange = {
                            code = it
                            if (error != null) onClearError()
                        },
                        modifier = Modifier.fillMaxWidth().height(112.dp),
                        placeholder = { Text("trove-pair:v3:…", color = TroveMuted, fontSize = 12.sp) },
                        textStyle = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace, color = TroveInk),
                        shape = RoundedCornerShape(12.dp),
                        enabled = !pairing,
                        colors = OutlinedTextFieldDefaults.colors(
                            focusedBorderColor = TroveAmber,
                            unfocusedBorderColor = TroveLine,
                            focusedContainerColor = TrovePaper,
                            unfocusedContainerColor = TrovePaper,
                            disabledContainerColor = TrovePaper2,
                        ),
                    )
                    val shownError = error ?: localError
                    if (shownError != null) {
                        Spacer(Modifier.height(10.dp))
                        Surface(shape = RoundedCornerShape(10.dp), color = TroveRoseSoft, modifier = Modifier.fillMaxWidth()) {
                            Text(
                                shownError,
                                color = Color(0xFF8E3B41),
                                style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.padding(10.dp),
                            )
                        }
                    }
                    Spacer(Modifier.height(12.dp))
                    Button(
                        onClick = { pairCode(code) },
                        enabled = !pairing && code.isNotBlank(),
                        modifier = Modifier.fillMaxWidth().height(50.dp),
                        shape = RoundedCornerShape(16.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = TroveAmber, contentColor = TroveInk),
                    ) {
                        if (pairing) {
                            CircularProgressIndicator(color = TroveInk, strokeWidth = 2.dp, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(10.dp))
                            Text("Pairing…", fontWeight = FontWeight.Bold)
                        } else {
                            Text("Pair with Hub or nearby device", fontWeight = FontWeight.Bold, fontSize = 15.sp)
                        }
                    }
                    if (pairing) {
                        Spacer(Modifier.height(8.dp))
                        if (pairingSafetyCode != null) {
                            Text(
                                "Safety code: $pairingSafetyCode — confirm it matches the code on the other device, then approve there.",
                                style = MaterialTheme.typography.bodySmall,
                                color = TroveInk2,
                            )
                        } else {
                            Text(
                                "For a Hub code, approve “$deviceName” in the Hub's Devices page.",
                                style = MaterialTheme.typography.bodySmall,
                                color = TroveMuted,
                            )
                        }
                    }
                }
            }

            Spacer(Modifier.height(14.dp))
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(horizontal = 4.dp)) {
                Icon(Icons.Outlined.Lock, contentDescription = null, tint = TroveMoss, modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(8.dp))
                Text(
                    "Sync is end-to-end encrypted with Noise over HTTPS/WSS. There is no Trove cloud.",
                    style = MaterialTheme.typography.bodySmall,
                    color = TroveMuted,
                )
            }
            Spacer(Modifier.height(6.dp))
            TextButton(onClick = onUseWithoutHub, enabled = !pairing, modifier = Modifier.align(Alignment.CenterHorizontally)) {
                Text("Use Trove without a Hub", color = TroveInk2, fontWeight = FontWeight.SemiBold)
            }
        }

        if (scannerOpen) {
            QrScannerScreen(
                onScanned = { scanned ->
                    scannerOpen = false
                    code = scanned
                    onClearError()
                    pairCode(scanned)
                },
                onClose = { scannerOpen = false },
            )
        }
    }
}

// ───────────────────────────── main scaffold ─────────────────────────────

@Composable
private fun MainScaffold(ui: TroveUiState, vm: TroveViewModel) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    var showRepairDialog by remember { mutableStateOf(false) }
    Scaffold(
        containerColor = TrovePaper,
        bottomBar = {
            NavigationBar(containerColor = TroveCard, tonalElevation = 0.dp) {
                NavigationBarItem(
                    selected = tab == 0,
                    onClick = { tab = 0 },
                    icon = { Icon(Icons.Outlined.Image, contentDescription = null) },
                    label = { Text("Library") },
                    colors = troveNavColors(),
                )
                NavigationBarItem(
                    selected = tab == 1,
                    onClick = { tab = 1 },
                    icon = { Icon(Icons.Outlined.Devices, contentDescription = null) },
                    label = { Text("Devices") },
                    colors = troveNavColors(),
                )
                NavigationBarItem(
                    selected = tab == 2,
                    onClick = { tab = 2 },
                    icon = { Icon(Icons.Outlined.Settings, contentDescription = null) },
                    label = { Text("Settings") },
                    colors = troveNavColors(),
                )
            }
        },
    ) { inner ->
        Column(Modifier.fillMaxSize().padding(inner)) {
            if (ui.revoked) {
                RevokedBanner(onRepair = { showRepairDialog = true })
            }
            Box(Modifier.weight(1f)) {
                when (tab) {
                    0 -> LibraryScreen(ui, vm)
                    1 -> DevicesScreen(ui, vm)
                    else -> SettingsScreen(ui, vm, onRepair = { showRepairDialog = true })
                }
            }
        }
        if (showRepairDialog) {
            AlertDialog(
                onDismissRequest = { showRepairDialog = false },
                containerColor = TroveCard,
                title = { Text("Re-pair this phone?", color = TroveInk, fontWeight = FontWeight.Bold) },
                text = {
                    Text(
                        "Trove will clear the local vault on this phone and return to the pairing screen. After you scan a new Hub QR code, your Hub library syncs back. Anything that exists only on this phone will be removed.",
                        style = MaterialTheme.typography.bodySmall,
                        color = TroveInk2,
                    )
                },
                confirmButton = {
                    TextButton(onClick = {
                        showRepairDialog = false
                        vm.resetForRepair()
                    }) {
                        Text("Clear & re-pair", color = Color(0xFF8E3B41), fontWeight = FontWeight.Bold)
                    }
                },
                dismissButton = {
                    TextButton(onClick = { showRepairDialog = false }) {
                        Text("Cancel", color = TroveInk2, fontWeight = FontWeight.SemiBold)
                    }
                },
            )
        }
    }
}

@Composable
private fun RevokedBanner(onRepair: () -> Unit) {
    Surface(color = TroveRoseSoft, modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Outlined.Warning, contentDescription = null, tint = Color(0xFF8E3B41), modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(8.dp))
            Text(
                "This phone was removed from your Hub. Re-pair to sync again.",
                color = Color(0xFF8E3B41),
                style = MaterialTheme.typography.bodySmall,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = onRepair) {
                Text("Re-pair", color = Color(0xFF8E3B41), fontWeight = FontWeight.Bold)
            }
        }
    }
}

@Composable
private fun troveNavColors() = NavigationBarItemDefaults.colors(
    selectedIconColor = Color(0xFF6A3507),
    selectedTextColor = TroveInk,
    indicatorColor = Color(0xFFF8DDBA),
    unselectedIconColor = TroveInk2,
    unselectedTextColor = TroveMuted,
)

// ───────────────────────────── library ─────────────────────────────

@Composable
private fun LibraryScreen(ui: TroveUiState, vm: TroveViewModel) {
    var query by rememberSaveable { mutableStateOf("") }
    var category by rememberSaveable { mutableStateOf<Category?>(null) }

    val activeFiles = remember(ui.files) { ui.files.filter { !it.trashed } }
    val filtered = remember(activeFiles, query, category) {
        val needle = query.trim().lowercase()
        activeFiles
            .filter { category == null || it.category == category }
            .filter {
                needle.isEmpty() || it.name.lowercase().contains(needle) ||
                    it.tags.any { tag -> tag.lowercase().contains(needle) } ||
                    categoryLabel(it.category).lowercase().contains(needle)
            }
            .sortedByDescending { it.addedAt }
    }
    val counts = remember(activeFiles) {
        Category.entries.associateWith { cat -> activeFiles.count { it.category == cat } }
    }

    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        Spacer(Modifier.height(8.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text("Trove", style = MaterialTheme.typography.headlineMedium, color = TroveInk)
                Text("Your files, close by.", style = MaterialTheme.typography.bodySmall, color = TroveMuted)
            }
            SyncPill(ui, onClick = vm::syncNow)
        }
        Spacer(Modifier.height(10.dp))
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            modifier = Modifier.fillMaxWidth(),
            placeholder = { Text("Search files and tags", color = TroveMuted, fontSize = 13.sp) },
            leadingIcon = { Icon(Icons.Outlined.Search, contentDescription = null, tint = TroveMuted) },
            singleLine = true,
            shape = RoundedCornerShape(14.dp),
            textStyle = MaterialTheme.typography.bodyMedium.copy(color = TroveInk),
            colors = OutlinedTextFieldDefaults.colors(
                focusedBorderColor = TroveAmber,
                unfocusedBorderColor = TroveLine,
                focusedContainerColor = TroveCard,
                unfocusedContainerColor = TroveCard,
                cursorColor = TroveInk,
            ),
        )
        Spacer(Modifier.height(10.dp))
        Row(
            modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            CategoryChip("All ${activeFiles.size}", category == null) { category = null }
            Category.entries.forEach { cat ->
                CategoryChip("${categoryLabel(cat)} ${counts[cat] ?: 0}", category == cat) {
                    category = if (category == cat) null else cat
                }
            }
        }
        Spacer(Modifier.height(6.dp))

        if (filtered.isEmpty()) {
            Column(
                modifier = Modifier.fillMaxSize().padding(bottom = 40.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Surface(shape = RoundedCornerShape(18.dp), color = TrovePaper2) {
                    Icon(
                        Icons.Outlined.Folder,
                        contentDescription = null,
                        tint = TroveMuted,
                        modifier = Modifier.padding(14.dp).size(28.dp),
                    )
                }
                Spacer(Modifier.height(14.dp))
                Text(
                    if (activeFiles.isEmpty()) "Your trove is ready" else "Nothing matches",
                    style = MaterialTheme.typography.titleLarge,
                    color = TroveInk,
                )
                Spacer(Modifier.height(6.dp))
                Text(
                    if (activeFiles.isEmpty()) {
                        if (ui.hubUrl == null) "Saved files will appear here. Share a file into Trove from any app."
                        else "Tap Sync now to pull files from your Hub, or share a file into Trove."
                    } else {
                        "Try a different search or clear the filters."
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = TroveMuted,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.padding(horizontal = 28.dp),
                )
                if (activeFiles.isEmpty() && ui.hubUrl != null) {
                    Spacer(Modifier.height(14.dp))
                    Button(
                        onClick = vm::syncNow,
                        enabled = !ui.syncing,
                        shape = RoundedCornerShape(14.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = TroveInk, contentColor = Color(0xFFFBF0DE)),
                    ) {
                        Icon(Icons.Outlined.Sync, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(6.dp))
                        Text(if (ui.syncing) "Syncing…" else "Sync now")
                    }
                }
            }
        } else {
            LazyVerticalGrid(
                columns = GridCells.Fixed(2),
                modifier = Modifier.fillMaxSize(),
                contentPadding = androidx.compose.foundation.layout.PaddingValues(top = 6.dp, bottom = 18.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                items(filtered, key = { it.contentHash }) { file ->
                    FileCard(file = file, vm = vm, onClick = { vm.openFile(file) })
                }
            }
        }
    }

    ui.selectedFile?.let { file ->
        FileDetailSheet(file = file, vm = vm, onDismiss = vm::closeFile)
    }
}

@Composable
private fun SyncPill(ui: TroveUiState, onClick: () -> Unit) {
    val hasPeers = ui.devices.any { !it.isSelf && !it.revoked }
    val localOnly = ui.hubUrl == null && !hasPeers
    val bg = when {
        ui.syncing -> TroveAmberSoft
        localOnly -> TrovePaper2
        ui.syncError != null -> TroveRoseSoft
        else -> TroveMossSoft
    }
    val fg = when {
        ui.syncing -> TroveAmberDeep
        localOnly -> TroveMuted
        ui.syncError != null -> Color(0xFF8E3B41)
        else -> Color(0xFF2C5D43)
    }
    val label = when {
        ui.syncing -> "Syncing…"
        localOnly -> "Local only"
        ui.hubUrl == null && ui.syncError == null -> "LAN"
        ui.syncError != null -> "Sync issue"
        else -> "Synced"
    }
    Surface(
        shape = CircleShape,
        color = bg,
        modifier = Modifier.clip(CircleShape).clickable(onClick = onClick),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 11.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (ui.syncing) {
                CircularProgressIndicator(color = TroveAmberDeep, strokeWidth = 2.dp, modifier = Modifier.size(12.dp))
            } else {
                Icon(
                    if (ui.hubUrl != null) Icons.Outlined.Sync else if (hasPeers) Icons.Outlined.Devices else Icons.Outlined.CloudOff,
                    contentDescription = null,
                    tint = fg,
                    modifier = Modifier.size(14.dp),
                )
            }
            Spacer(Modifier.width(5.dp))
            Text(label, color = fg, style = MaterialTheme.typography.labelMedium, fontSize = 11.sp)
        }
    }
}

@Composable
private fun CategoryChip(label: String, selected: Boolean, onClick: () -> Unit) {
    val shape = RoundedCornerShape(10.dp)
    Surface(
        shape = shape,
        color = if (selected) Color(0xFFF8DDBA) else Color.Transparent,
        modifier = Modifier
            .clip(shape)
            .then(if (selected) Modifier else Modifier.border(1.dp, TroveLine, shape))
            .clickable(onClick = onClick),
    ) {
        Text(
            label,
            color = if (selected) Color(0xFF6A3507) else TroveInk2,
            style = MaterialTheme.typography.labelMedium,
            fontSize = 11.5.sp,
            modifier = Modifier.padding(horizontal = 11.dp, vertical = 8.dp),
        )
    }
}

@Composable
private fun FileCard(file: FileSummary, vm: TroveViewModel, onClick: () -> Unit) {
    val bitmap by produceState<ImageBitmap?>(initialValue = null, key1 = file.contentHash, key2 = file.localAvailable) {
        value = vm.preview(file)
    }
    Card(
        shape = RoundedCornerShape(18.dp),
        colors = CardDefaults.cardColors(containerColor = TroveCard),
        elevation = CardDefaults.cardElevation(defaultElevation = 1.dp),
        modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(18.dp)).clickable(onClick = onClick),
    ) {
        Column(Modifier.padding(6.dp)) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(1.35f)
                    .clip(RoundedCornerShape(13.dp))
                    .background(categoryBrush(file.category)),
            ) {
                if (bitmap != null) {
                    Image(
                        bitmap = bitmap!!,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                } else {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Icon(
                            categoryIcon(file.category),
                            contentDescription = null,
                            tint = categoryInk(file.category),
                            modifier = Modifier.size(30.dp),
                        )
                    }
                }
                Surface(
                    shape = RoundedCornerShape(8.dp),
                    color = categoryBadgeColor(file.category),
                    modifier = Modifier.align(Alignment.TopStart).padding(7.dp),
                ) {
                    Text(
                        categoryLabel(file.category),
                        color = categoryInk(file.category),
                        style = MaterialTheme.typography.labelSmall,
                        fontSize = 9.sp,
                        fontWeight = FontWeight.Bold,
                        modifier = Modifier.padding(horizontal = 6.dp, vertical = 3.dp),
                    )
                }
                if (!file.localAvailable) {
                    Surface(
                        shape = RoundedCornerShape(8.dp),
                        color = Color(0xCC211C16),
                        modifier = Modifier.align(Alignment.TopEnd).padding(7.dp),
                    ) {
                        Text(
                            "On Hub",
                            color = Color(0xFFFBF0DE),
                            style = MaterialTheme.typography.labelSmall,
                            fontSize = 9.sp,
                            modifier = Modifier.padding(horizontal = 6.dp, vertical = 3.dp),
                        )
                    }
                }
                if (file.starred) {
                    Surface(
                        shape = CircleShape,
                        color = Color(0xCC211C16),
                        modifier = Modifier.align(Alignment.BottomEnd).padding(7.dp),
                    ) {
                        Icon(
                            Icons.Outlined.Star,
                            contentDescription = "Starred",
                            tint = Color(0xFFF8D28F),
                            modifier = Modifier.padding(4.dp).size(13.dp),
                        )
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
            Text(
                file.name,
                style = MaterialTheme.typography.titleSmall,
                fontSize = 12.5.sp,
                color = TroveInk,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(horizontal = 3.dp),
            )
            Spacer(Modifier.height(2.dp))
            Text(
                "${formatBytes(file.size)} · ${if (file.localAvailable) "On this phone" else "On Hub"}",
                style = MaterialTheme.typography.bodySmall,
                fontSize = 10.sp,
                color = TroveMuted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(horizontal = 3.dp),
            )
            Spacer(Modifier.height(6.dp))
            Row(
                modifier = Modifier.padding(horizontal = 3.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                file.tags.take(2).forEach { tag -> TagPill(tag) }
            }
            Spacer(Modifier.height(4.dp))
        }
    }
}

@Composable
private fun TagPill(tag: String) {
    Surface(shape = CircleShape, color = Color(0xFFF1E8DA)) {
        Text(
            tag,
            color = TroveInk2,
            style = MaterialTheme.typography.labelSmall,
            fontSize = 9.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.padding(horizontal = 7.dp, vertical = 3.dp),
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FileDetailSheet(file: FileSummary, vm: TroveViewModel, onDismiss: () -> Unit) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val screenHeight = LocalConfiguration.current.screenHeightDp.dp
    val heroHeight = (screenHeight * 0.46f).coerceIn(240.dp, 460.dp)
    val bitmap by produceState<ImageBitmap?>(initialValue = null, key1 = file.contentHash, key2 = file.localAvailable) {
        value = vm.detailPreview(file)
    }
    val textContent by produceState<String?>(initialValue = null, key1 = file.contentHash, key2 = file.localAvailable) {
        value = vm.textPreview(file)
    }
    val uriHandler = LocalUriHandler.current
    val linkUrl = remember(textContent) { textContent?.let { TroveRepository.firstLink(it) } }
    var showDetails by remember(file.contentHash) { mutableStateOf(false) }
    var sharing by remember(file.contentHash) { mutableStateOf(false) }
    var shareError by remember(file.contentHash) { mutableStateOf<String?>(null) }
    var showRename by remember(file.contentHash) { mutableStateOf(false) }
    var renameText by remember(file.contentHash) { mutableStateOf(file.name) }
    var showCategoryMenu by remember(file.contentHash) { mutableStateOf(false) }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = TroveCard,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
        ) {
            // Content first: large, uncropped preview dominates the sheet.
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(heroHeight)
                    .clip(RoundedCornerShape(18.dp))
                    .then(
                        if (bitmap != null || textContent != null) Modifier.background(TrovePaper)
                        else Modifier.background(categoryBrush(file.category)),
                    ),
                contentAlignment = Alignment.Center,
            ) {
                if (bitmap != null) {
                    Image(
                        bitmap = bitmap!!,
                        contentDescription = file.name,
                        contentScale = ContentScale.Fit,
                        modifier = Modifier.fillMaxSize().padding(6.dp),
                    )
                } else if (textContent != null) {
                    SelectionContainer {
                        Text(
                            textContent!!,
                            color = TroveInk,
                            style = MaterialTheme.typography.bodySmall,
                            fontSize = 13.sp,
                            lineHeight = 19.sp,
                            modifier = Modifier
                                .fillMaxSize()
                                .verticalScroll(rememberScrollState())
                                .padding(14.dp),
                        )
                    }
                } else {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Icon(
                            categoryIcon(file.category),
                            contentDescription = null,
                            tint = categoryInk(file.category),
                            modifier = Modifier.size(56.dp),
                        )
                        Surface(shape = RoundedCornerShape(8.dp), color = categoryBadgeColor(file.category)) {
                            Text(
                                file.name.substringAfterLast('.', "").takeIf { it.isNotEmpty() && it.length <= 6 }?.uppercase()
                                    ?: categoryLabel(file.category).uppercase(),
                                color = categoryInk(file.category),
                                style = MaterialTheme.typography.labelSmall,
                                fontWeight = FontWeight.Bold,
                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                            )
                        }
                    }
                }
            }
            Spacer(Modifier.height(14.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    file.name,
                    style = MaterialTheme.typography.titleLarge,
                    color = TroveInk,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = {
                    renameText = file.name
                    showRename = true
                }) {
                    Text("Rename", color = TroveInk2, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                }
            }
            Spacer(Modifier.height(4.dp))
            Text(
                "${formatBytes(file.size)} · ${file.mime} · ${if (file.localAvailable) "on this phone" else "on the Hub"}",
                style = MaterialTheme.typography.bodySmall,
                color = TroveMuted,
            )
            if (file.tags.isNotEmpty()) {
                Spacer(Modifier.height(10.dp))
                Row(
                    modifier = Modifier.horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    file.tags.forEach { tag -> TagPill(tag) }
                }
            }
            Spacer(Modifier.height(10.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box {
                    OutlinedButton(
                        onClick = { showCategoryMenu = true },
                        shape = RoundedCornerShape(20.dp),
                        contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 14.dp, vertical = 6.dp),
                    ) {
                        Text(
                            "Category: ${categoryLabel(file.category)}",
                            style = MaterialTheme.typography.labelMedium,
                            color = TroveInk,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                    DropdownMenu(
                        expanded = showCategoryMenu,
                        onDismissRequest = { showCategoryMenu = false },
                        containerColor = TroveCard,
                    ) {
                        DropdownMenuItem(
                            text = { Text("Auto (${categoryLabel(file.autoCategory)})", color = TroveInk) },
                            onClick = {
                                vm.setCategory(file, null)
                                showCategoryMenu = false
                            },
                        )
                        Category.entries.forEach { cat ->
                            DropdownMenuItem(
                                text = { Text(categoryLabel(cat), color = TroveInk) },
                                onClick = {
                                    vm.setCategory(file, cat)
                                    showCategoryMenu = false
                                },
                            )
                        }
                    }
                }
            }
            if (linkUrl != null) {
                Spacer(Modifier.height(12.dp))
                Button(
                    onClick = {
                        try {
                            uriHandler.openUri(linkUrl)
                        } catch (e: Exception) {
                            shareError = e.message ?: "Could not open the link"
                        }
                    },
                    modifier = Modifier.fillMaxWidth().height(48.dp),
                    shape = RoundedCornerShape(16.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = TroveMoss, contentColor = Color(0xFFFBF7EF)),
                ) {
                    Icon(Icons.Outlined.OpenInNew, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(8.dp))
                    Text("Open link in browser", fontWeight = FontWeight.Bold, fontSize = 15.sp)
                }
            }
            Spacer(Modifier.height(14.dp))
            Button(
                onClick = {
                    if (sharing) return@Button
                    sharing = true
                    shareError = null
                    scope.launch {
                        val exported = vm.exportForShare(file)
                        sharing = false
                        if (exported == null) {
                            shareError = if (file.localAvailable) {
                                "Could not prepare this file for sharing."
                            } else {
                                "Sync this file to your phone before sharing."
                            }
                            return@launch
                        }
                        try {
                            val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", exported)
                            val send = Intent(Intent.ACTION_SEND).apply {
                                type = file.mime.ifBlank { "*/*" }
                                putExtra(Intent.EXTRA_STREAM, uri)
                                clipData = ClipData.newUri(context.contentResolver, file.name, uri)
                                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                            }
                            context.startActivity(Intent.createChooser(send, "Open ${file.name} in another app"))
                        } catch (e: Exception) {
                            shareError = e.message ?: "Could not open the share sheet"
                        }
                    }
                },
                enabled = file.localAvailable && !sharing,
                modifier = Modifier.fillMaxWidth().height(50.dp),
                shape = RoundedCornerShape(16.dp),
                colors = ButtonDefaults.buttonColors(containerColor = TroveAmber, contentColor = TroveInk),
            ) {
                if (sharing) {
                    CircularProgressIndicator(color = TroveInk, strokeWidth = 2.dp, modifier = Modifier.size(18.dp))
                } else {
                    Icon(Icons.Outlined.Share, contentDescription = null, modifier = Modifier.size(18.dp))
                }
                Spacer(Modifier.width(8.dp))
                Text(
                    if (sharing) "Preparing…" else if (file.localAvailable) "Share / Open in…" else "Sync to this phone to share",
                    fontWeight = FontWeight.Bold,
                    fontSize = 15.sp,
                )
            }
            if (shareError != null) {
                Spacer(Modifier.height(8.dp))
                Surface(shape = RoundedCornerShape(10.dp), color = TroveRoseSoft, modifier = Modifier.fillMaxWidth()) {
                    Text(
                        shareError!!,
                        color = Color(0xFF8E3B41),
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.padding(10.dp),
                    )
                }
            }
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = { vm.togglePin(file) },
                    modifier = Modifier.weight(1f).height(40.dp),
                    shape = RoundedCornerShape(20.dp),
                    contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 8.dp),
                ) {
                    Text(
                        if (file.preference == FilePreference.PIN) "Unpin" else "Keep on device",
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 12.sp,
                        maxLines = 1,
                    )
                }
                OutlinedButton(
                    onClick = { vm.toggleNeverAuto(file) },
                    modifier = Modifier.weight(1f).height(40.dp),
                    shape = RoundedCornerShape(20.dp),
                    contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 8.dp),
                ) {
                    Text(
                        if (file.preference == FilePreference.NEVER_AUTO) "Auto-fetch on" else "No auto-fetch",
                        fontWeight = FontWeight.SemiBold,
                        fontSize = 12.sp,
                        maxLines = 1,
                    )
                }
            }
            Spacer(Modifier.height(10.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(
                    onClick = { vm.toggleStar(file) },
                    modifier = Modifier.weight(1f).height(46.dp),
                    shape = RoundedCornerShape(23.dp),
                ) {
                    Icon(Icons.Outlined.Star, contentDescription = null, modifier = Modifier.size(17.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(if (file.starred) "Unstar" else "Star", fontWeight = FontWeight.SemiBold)
                }
                Button(
                    onClick = { vm.trashFile(file) },
                    modifier = Modifier.weight(1f).height(46.dp),
                    shape = RoundedCornerShape(23.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = TroveInk, contentColor = Color(0xFFFBF0DE)),
                ) {
                    Icon(Icons.Outlined.Delete, contentDescription = null, modifier = Modifier.size(17.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("Move to Trash", fontWeight = FontWeight.SemiBold)
                }
            }
            Spacer(Modifier.height(14.dp))
            // Metadata stays available but secondary and collapsed by default.
            Card(
                shape = RoundedCornerShape(16.dp),
                colors = CardDefaults.cardColors(containerColor = TrovePaper),
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(16.dp))
                    .clickable { showDetails = !showDetails },
            ) {
                Column(Modifier.padding(14.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            "Details",
                            style = MaterialTheme.typography.bodyMedium,
                            color = TroveInk2,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.weight(1f),
                        )
                        Icon(
                            if (showDetails) Icons.Outlined.ExpandLess else Icons.Outlined.ExpandMore,
                            contentDescription = if (showDetails) "Hide details" else "Show details",
                            tint = TroveInk2,
                            modifier = Modifier.size(20.dp),
                        )
                    }
                    if (showDetails) {
                        Spacer(Modifier.height(10.dp))
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            MetaRow("Category", categoryLabel(file.category))
                            MetaRow("Auto category", categoryLabel(file.autoCategory))
                            MetaRow("Availability", if (file.localAvailable) "On this phone" else "On Hub only")
                            MetaRow("Sync preference", preferenceLabel(file.preference))
                            MetaRow("Auto tags", if (file.autoTags.isEmpty()) "—" else file.autoTags.joinToString(", "))
                            MetaRow("Fingerprint", file.contentHash.take(16) + "…")
                        }
                    }
                }
            }
            if (file.localAvailable) {
                Spacer(Modifier.height(8.dp))
                TextButton(
                    onClick = { vm.removeLocalCopy(file) },
                    modifier = Modifier.align(Alignment.CenterHorizontally),
                ) {
                    Text("Remove local copy", color = Color(0xFF8E3B41), fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                }
            }
        }
    }
    if (showRename) {
        AlertDialog(
            onDismissRequest = { showRename = false },
            containerColor = TroveCard,
            title = { Text("Rename file", color = TroveInk, fontWeight = FontWeight.Bold) },
            text = {
                OutlinedTextField(
                    value = renameText,
                    onValueChange = { renameText = it },
                    singleLine = true,
                    textStyle = MaterialTheme.typography.bodyMedium.copy(color = TroveInk),
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedBorderColor = TroveAmber,
                        unfocusedBorderColor = TroveLine,
                    ),
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    vm.renameFile(file, renameText)
                    showRename = false
                }) {
                    Text("Rename", color = TroveAmberDeep, fontWeight = FontWeight.Bold)
                }
            },
            dismissButton = {
                TextButton(onClick = { showRename = false }) {
                    Text("Cancel", color = TroveInk2, fontWeight = FontWeight.SemiBold)
                }
            },
        )
    }
}

private fun preferenceLabel(preference: FilePreference): String = when (preference) {
    FilePreference.PIN -> "Pinned to this phone"
    FilePreference.NEVER_AUTO -> "Never auto-fetch"
    FilePreference.DEFAULT -> "Follows device policy"
}

@Composable
private fun MetaRow(label: String, value: String) {
    Row(Modifier.fillMaxWidth()) {
        Text(label, style = MaterialTheme.typography.bodySmall, color = TroveMuted, modifier = Modifier.width(104.dp))
        Text(value, style = MaterialTheme.typography.bodySmall, color = TroveInk2, fontWeight = FontWeight.SemiBold)
    }
}

// ───────────────────────────── devices / settings ─────────────────────────────

@Composable
private fun DevicesScreen(ui: TroveUiState, vm: TroveViewModel) {
    val context = LocalContext.current
    var lanAddress by rememberSaveable { mutableStateOf("") }
    var lanDeviceId by rememberSaveable { mutableStateOf("") }
    var adoptCode by rememberSaveable { mutableStateOf("") }
    var pendingLanAction by remember { mutableStateOf<(() -> Unit)?>(null) }
    val permissionLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val action = pendingLanAction
        pendingLanAction = null
        if (granted) action?.invoke() else vm.onLocalNetworkPermissionDenied()
    }
    val requireLocalNetwork: (() -> Unit) -> Unit = { action ->
        val needed = Build.VERSION.SDK_INT >= 36 &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED
        if (needed) {
            pendingLanAction = action
            permissionLauncher.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
        } else {
            action()
        }
    }
    LaunchedEffect(ui.vaultId) {
        val granted = Build.VERSION.SDK_INT < 36 ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED
        if (granted && ui.vaultId != null) {
            vm.startLanDiscovery()
        }
    }
    val nearbyPeers = ui.lanPeers.filter { peer ->
        peer.vaultId == ui.vaultId &&
            peer.deviceId != ui.deviceId &&
            ui.devices.any { it.deviceId == peer.deviceId && !it.revoked }
    }
    val lanDevices = ui.devices.filter { !it.isSelf && !it.revoked }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 18.dp),
    ) {
        Spacer(Modifier.height(10.dp))
        Text("Devices", style = MaterialTheme.typography.headlineMedium, color = TroveInk)
        Spacer(Modifier.height(4.dp))
        Text("Your Hub and paired nearby devices are trusted peers with their own keys.", style = MaterialTheme.typography.bodySmall, color = TroveMuted)
        Spacer(Modifier.height(16.dp))

        Card(
            shape = RoundedCornerShape(20.dp),
            colors = CardDefaults.cardColors(containerColor = TroveCard),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(16.dp)) {
                Text("HUB CONNECTION", style = MaterialTheme.typography.labelSmall, color = TroveAmberDeep, letterSpacing = 1.sp)
                Spacer(Modifier.height(6.dp))
                if (ui.hubUrl != null) {
                    Text(ui.hubUrl, style = MaterialTheme.typography.titleMedium, color = TroveInk)
                    Spacer(Modifier.height(4.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Surface(shape = CircleShape, color = TroveMossSoft) {
                            Text(
                                if (ui.syncing) "Syncing" else "Paired",
                                color = Color(0xFF2C5D43),
                                style = MaterialTheme.typography.labelSmall,
                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
                            )
                        }
                        Spacer(Modifier.width(8.dp))
                        Text(ui.syncMessage ?: "Not synced yet", style = MaterialTheme.typography.bodySmall, color = TroveMuted)
                    }
                } else {
                    Text("Not paired", style = MaterialTheme.typography.titleMedium, color = TroveInk)
                    Spacer(Modifier.height(4.dp))
                    val lanPeers = ui.devices.count { !it.isSelf && !it.revoked }
                    Text(
                        if (lanPeers == 0) "This vault lives only on this phone."
                        else "Local network vault — $lanPeers trusted device${if (lanPeers == 1) "" else "s"} over LAN, no Hub.",
                        style = MaterialTheme.typography.bodySmall,
                        color = TroveMuted,
                    )
                }
                if (ui.syncError != null) {
                    Spacer(Modifier.height(10.dp))
                    Surface(shape = RoundedCornerShape(10.dp), color = TroveRoseSoft, modifier = Modifier.fillMaxWidth()) {
                        Text(
                            "Last sync failed: ${ui.syncError}",
                            color = Color(0xFF8E3B41),
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.padding(10.dp),
                        )
                    }
                }
                Spacer(Modifier.height(14.dp))
                Button(
                    onClick = vm::syncNow,
                    enabled = ui.vaultId != null && !ui.syncing,
                    modifier = Modifier.fillMaxWidth().height(46.dp),
                    shape = RoundedCornerShape(23.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = TroveInk, contentColor = Color(0xFFFBF0DE)),
                ) {
                    if (ui.syncing) {
                        CircularProgressIndicator(color = Color(0xFFFBF0DE), strokeWidth = 2.dp, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.width(8.dp))
                        Text("Syncing…")
                    } else {
                        Icon(Icons.Outlined.Sync, contentDescription = null, modifier = Modifier.size(17.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Sync now", fontWeight = FontWeight.SemiBold)
                    }
                }
                Spacer(Modifier.height(12.dp))
                MetaRow("Vault ID", (ui.vaultId ?: "—").take(16) + "…")
                Spacer(Modifier.height(6.dp))
                MetaRow("This device", vm.deviceName)
            }
        }

        if (ui.hubUrl == null) {
            Spacer(Modifier.height(14.dp))
            Card(
                shape = RoundedCornerShape(20.dp),
                colors = CardDefaults.cardColors(containerColor = TroveCard),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(Modifier.padding(16.dp)) {
                    Text("PAIR WITH HUB", style = MaterialTheme.typography.labelSmall, color = TroveAmberDeep, letterSpacing = 1.sp)
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "Enter a one-time code from Hub → Devices → Create pairing code. Your local files, tags, stars and categories are kept and synced into the Hub.",
                        style = MaterialTheme.typography.bodySmall,
                        color = TroveMuted,
                    )
                    Spacer(Modifier.height(10.dp))
                    OutlinedTextField(
                        value = adoptCode,
                        onValueChange = { adoptCode = it },
                        modifier = Modifier.fillMaxWidth().height(96.dp),
                        placeholder = { Text("trove-pair:v3:…", color = TroveMuted, fontSize = 12.sp) },
                        textStyle = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace, color = TroveInk),
                        shape = RoundedCornerShape(12.dp),
                        enabled = !ui.adopting,
                        colors = OutlinedTextFieldDefaults.colors(
                            focusedBorderColor = TroveAmber,
                            unfocusedBorderColor = TroveLine,
                            focusedContainerColor = TrovePaper,
                            unfocusedContainerColor = TrovePaper,
                        ),
                    )
                    if (ui.adoptError != null) {
                        Spacer(Modifier.height(8.dp))
                        Surface(shape = RoundedCornerShape(10.dp), color = TroveRoseSoft, modifier = Modifier.fillMaxWidth()) {
                            Text(
                                ui.adoptError,
                                color = Color(0xFF8E3B41),
                                style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.padding(10.dp),
                            )
                        }
                    }
                    Spacer(Modifier.height(12.dp))
                    Button(
                        onClick = { vm.adoptIntoHub(adoptCode) },
                        enabled = !ui.adopting && adoptCode.isNotBlank(),
                        modifier = Modifier.fillMaxWidth().height(46.dp),
                        shape = RoundedCornerShape(23.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = TroveAmber, contentColor = TroveInk),
                    ) {
                        if (ui.adopting) {
                            CircularProgressIndicator(color = TroveInk, strokeWidth = 2.dp, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(8.dp))
                            Text("Waiting for approval…", fontWeight = FontWeight.Bold)
                        } else {
                            Text("Link to Hub & keep local files", fontWeight = FontWeight.Bold)
                        }
                    }
                }
            }
        }

        Spacer(Modifier.height(14.dp))
        Card(
            shape = RoundedCornerShape(20.dp),
            colors = CardDefaults.cardColors(containerColor = TroveCard),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(16.dp)) {
                Text("PAIR NEARBY DEVICE (NO HUB)", style = MaterialTheme.typography.labelSmall, color = TroveAmberDeep, letterSpacing = 1.sp)
                Spacer(Modifier.height(6.dp))
                Text(
                    "Create a one-time code, then scan it on the other device (or paste it there). Both devices join the same vault and sync directly over your local network — no Hub involved.",
                    style = MaterialTheme.typography.bodySmall,
                    color = TroveMuted,
                )
                val pairingCode = ui.lanPairingCode
                if (pairingCode != null) {
                    Spacer(Modifier.height(10.dp))
                    val qr = remember(pairingCode) { qrCodeBitmap(pairingCode, 600) }
                    if (qr != null) {
                        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                            Image(
                                bitmap = qr,
                                contentDescription = "LAN pairing QR code",
                                modifier = Modifier
                                    .size(220.dp)
                                    .clip(RoundedCornerShape(12.dp))
                                    .background(Color.White)
                                    .padding(8.dp),
                            )
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(
                        pairingCode,
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 10.sp,
                        color = TroveInk2,
                        maxLines = 4,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(Modifier.height(8.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        OutlinedButton(
                            onClick = {
                                val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                                clipboard.setPrimaryClip(ClipData.newPlainText("Trove pairing code", pairingCode))
                            },
                            shape = RoundedCornerShape(18.dp),
                            contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 14.dp, vertical = 6.dp),
                        ) {
                            Text("Copy code", fontSize = 12.sp, color = TroveInk)
                        }
                        if (ui.lanPairing && ui.lanPairingRequest == null) {
                            Spacer(Modifier.weight(1f))
                            TextButton(onClick = { vm.cancelLanPairing() }) {
                                Text("Cancel", fontSize = 12.sp, color = TroveInk2, fontWeight = FontWeight.SemiBold)
                            }
                        }
                    }
                    if (ui.lanPairing && ui.lanPairingRequest == null) {
                        Spacer(Modifier.height(4.dp))
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            CircularProgressIndicator(color = TroveAmberDeep, strokeWidth = 2.dp, modifier = Modifier.size(14.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("Waiting for a nearby device…", style = MaterialTheme.typography.bodySmall, color = TroveMuted)
                        }
                    }
                    if (ui.lanPairingAddress != null) {
                        Spacer(Modifier.height(4.dp))
                        Text("Listening on ${ui.lanPairingAddress}", style = MaterialTheme.typography.bodySmall, fontSize = 10.sp, color = TroveMuted)
                    }
                    val request = ui.lanPairingRequest
                    if (request != null) {
                        Spacer(Modifier.height(12.dp))
                        Surface(
                            shape = RoundedCornerShape(14.dp),
                            color = TrovePaper,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Column(Modifier.padding(12.dp)) {
                                Text("PAIRING REQUEST", style = MaterialTheme.typography.labelSmall, color = TroveAmberDeep, letterSpacing = 1.sp)
                                Spacer(Modifier.height(4.dp))
                                Text("${request.name} · ${request.platform}", style = MaterialTheme.typography.titleSmall, color = TroveInk, fontWeight = FontWeight.Bold)
                                Spacer(Modifier.height(4.dp))
                                Text("Safety code: ${request.safetyCode}", style = MaterialTheme.typography.titleMedium, color = TroveInk, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold)
                                Spacer(Modifier.height(4.dp))
                                Text(
                                    "Confirm this matches the code shown on the other device, then approve.",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = TroveMuted,
                                )
                                Spacer(Modifier.height(10.dp))
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Button(
                                        onClick = { vm.approveLanPairing() },
                                        shape = RoundedCornerShape(18.dp),
                                        colors = ButtonDefaults.buttonColors(containerColor = TroveMoss, contentColor = Color.White),
                                        contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 16.dp, vertical = 6.dp),
                                    ) {
                                        Text("Approve", fontWeight = FontWeight.Bold, fontSize = 13.sp)
                                    }
                                    OutlinedButton(
                                        onClick = { vm.denyLanPairing() },
                                        shape = RoundedCornerShape(18.dp),
                                        contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 16.dp, vertical = 6.dp),
                                    ) {
                                        Text("Decline", fontSize = 13.sp, color = TroveInk, fontWeight = FontWeight.SemiBold)
                                    }
                                }
                            }
                        }
                    }
                } else {
                    Spacer(Modifier.height(10.dp))
                    Button(
                        onClick = { requireLocalNetwork { vm.createLanPairingInvite() } },
                        enabled = ui.vaultId != null && !ui.lanPairing,
                        modifier = Modifier.fillMaxWidth().height(46.dp),
                        shape = RoundedCornerShape(23.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = TroveAmber, contentColor = TroveInk),
                    ) {
                        Icon(Icons.Outlined.QrCodeScanner, contentDescription = null, modifier = Modifier.size(17.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Create pairing code", fontWeight = FontWeight.Bold)
                    }
                }
                if (ui.lanPairingMessage != null) {
                    Spacer(Modifier.height(8.dp))
                    Text(ui.lanPairingMessage, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.SemiBold, color = Color(0xFF2C5D43))
                }
                if (ui.lanPairingError != null) {
                    Spacer(Modifier.height(8.dp))
                    Surface(shape = RoundedCornerShape(10.dp), color = TroveRoseSoft, modifier = Modifier.fillMaxWidth()) {
                        Text(
                            ui.lanPairingError,
                            color = Color(0xFF8E3B41),
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.padding(10.dp),
                        )
                    }
                }
            }
        }

        Spacer(Modifier.height(14.dp))
        Card(
            shape = RoundedCornerShape(20.dp),
            colors = CardDefaults.cardColors(containerColor = TroveCard),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(Modifier.padding(16.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("NEARBY (LAN)", style = MaterialTheme.typography.labelSmall, color = TroveAmberDeep, letterSpacing = 1.sp)
                    Spacer(Modifier.weight(1f))
                    Text(
                        if (ui.lanEnabled) "Discoverable" else "Off",
                        style = MaterialTheme.typography.bodySmall,
                        color = TroveMuted,
                    )
                    Spacer(Modifier.width(8.dp))
                    Switch(
                        checked = ui.lanEnabled,
                        onCheckedChange = { checked -> requireLocalNetwork { vm.setLanEnabled(checked) } },
                        enabled = ui.vaultId != null,
                    )
                }
                Spacer(Modifier.height(4.dp))
                Text(
                    ui.lanStatus ?: "Sync directly with paired devices on this network using Noise-encrypted TCP, without going through the Hub.",
                    style = MaterialTheme.typography.bodySmall,
                    color = TroveMuted,
                )
                if (nearbyPeers.isNotEmpty()) {
                    Spacer(Modifier.height(10.dp))
                    nearbyPeers.forEach { peer ->
                        val name = ui.devices.firstOrNull { it.deviceId == peer.deviceId }?.name ?: peer.name
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(Icons.Outlined.Devices, contentDescription = null, tint = TroveInk2, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(8.dp))
                            Column(Modifier.weight(1f)) {
                                Text(name, style = MaterialTheme.typography.titleSmall, color = TroveInk)
                                Text(peer.address, style = MaterialTheme.typography.bodySmall, color = TroveMuted)
                            }
                            Button(
                                onClick = { requireLocalNetwork { vm.syncWithLan(peer.address, peer.deviceId, name) } },
                                enabled = !ui.syncing,
                                shape = RoundedCornerShape(18.dp),
                                colors = ButtonDefaults.buttonColors(containerColor = TroveAmber, contentColor = TroveInk),
                                contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 14.dp, vertical = 6.dp),
                            ) {
                                Text("Sync", fontWeight = FontWeight.Bold, fontSize = 12.sp)
                            }
                        }
                    }
                }
                Spacer(Modifier.height(10.dp))
                Surface(shape = RoundedCornerShape(1.dp), color = TroveLine, modifier = Modifier.fillMaxWidth().height(1.dp)) {}
                Spacer(Modifier.height(10.dp))
                Text("Sync by address", style = MaterialTheme.typography.labelSmall, color = TroveInk2, fontWeight = FontWeight.SemiBold)
                Spacer(Modifier.height(6.dp))
                Row(
                    modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    lanDevices.forEach { device ->
                        val selected = lanDeviceId == device.deviceId
                        Surface(
                            shape = RoundedCornerShape(10.dp),
                            color = if (selected) Color(0xFFF8DDBA) else Color.Transparent,
                            modifier = Modifier
                                .clip(RoundedCornerShape(10.dp))
                                .then(if (selected) Modifier else Modifier.border(1.dp, TroveLine, RoundedCornerShape(10.dp)))
                                .clickable { lanDeviceId = device.deviceId },
                        ) {
                            Text(
                                device.name,
                                style = MaterialTheme.typography.labelMedium,
                                fontSize = 11.5.sp,
                                color = if (selected) Color(0xFF6A3507) else TroveInk2,
                                modifier = Modifier.padding(horizontal = 10.dp, vertical = 7.dp),
                            )
                        }
                    }
                }
                Spacer(Modifier.height(8.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(
                        value = lanAddress,
                        onValueChange = { lanAddress = it },
                        modifier = Modifier.weight(1f),
                        placeholder = { Text("ip:port", color = TroveMuted, fontSize = 12.sp) },
                        singleLine = true,
                        textStyle = MaterialTheme.typography.bodySmall.copy(color = TroveInk),
                        shape = RoundedCornerShape(10.dp),
                        colors = OutlinedTextFieldDefaults.colors(
                            focusedBorderColor = TroveAmber,
                            unfocusedBorderColor = TroveLine,
                            focusedContainerColor = TrovePaper,
                            unfocusedContainerColor = TrovePaper,
                        ),
                    )
                    Spacer(Modifier.width(8.dp))
                    Button(
                        onClick = {
                            val name = lanDevices.firstOrNull { it.deviceId == lanDeviceId }?.name ?: "LAN peer"
                            requireLocalNetwork { vm.syncWithLan(lanAddress, lanDeviceId, name) }
                        },
                        enabled = !ui.syncing && lanAddress.isNotBlank() && lanDeviceId.isNotEmpty(),
                        shape = RoundedCornerShape(18.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = TroveInk, contentColor = Color(0xFFFBF0DE)),
                    ) {
                        Text("Sync", fontWeight = FontWeight.SemiBold, fontSize = 12.sp)
                    }
                }
            }
        }

        Spacer(Modifier.height(14.dp))
        Text("Trusted devices", style = MaterialTheme.typography.titleMedium, color = TroveInk, modifier = Modifier.padding(horizontal = 4.dp))
        Spacer(Modifier.height(8.dp))
        ui.devices.forEach { device ->
            Card(
                shape = RoundedCornerShape(16.dp),
                colors = CardDefaults.cardColors(containerColor = TroveCard),
                modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
            ) {
                Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Surface(shape = RoundedCornerShape(12.dp), color = TroveInk, modifier = Modifier.size(38.dp)) {
                        Box(contentAlignment = Alignment.Center) {
                            Text(device.name.take(1).uppercase(), color = TroveAmberSoft, fontWeight = FontWeight.Bold, fontSize = 16.sp)
                        }
                    }
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(device.name, style = MaterialTheme.typography.titleSmall, color = TroveInk)
                        Text(
                            "${device.platform} · ${if (device.isSelf) "this phone" else "paired"}",
                            style = MaterialTheme.typography.bodySmall,
                            color = TroveMuted,
                        )
                    }
                    if (device.revoked) {
                        Text("Revoked", color = TroveRose, style = MaterialTheme.typography.labelSmall)
                    }
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        Row(verticalAlignment = Alignment.Top, modifier = Modifier.padding(horizontal = 4.dp)) {
            Icon(Icons.Outlined.Lock, contentDescription = null, tint = TroveMoss, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(8.dp))
            Text(
                "Sync uses Noise XX over HTTPS/WSS to your own Hub. No Trove cloud, no analytics.",
                style = MaterialTheme.typography.bodySmall,
                color = TroveMuted,
            )
        }
        Spacer(Modifier.height(20.dp))
    }
}

@Composable
private fun SettingsScreen(ui: TroveUiState, vm: TroveViewModel, onRepair: () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 18.dp),
    ) {
        Spacer(Modifier.height(10.dp))
        Text("Settings", style = MaterialTheme.typography.headlineMedium, color = TroveInk)
        Spacer(Modifier.height(16.dp))

        Card(
            shape = RoundedCornerShape(20.dp),
            colors = CardDefaults.cardColors(containerColor = TroveCard),
            modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp),
        ) {
            Column(Modifier.padding(16.dp)) {
                Text("Storage", style = MaterialTheme.typography.titleMedium, color = TroveInk)
                Spacer(Modifier.height(6.dp))
                Text(
                    "Files and the ledger live in this app's private storage and are excluded from Android cloud backup.",
                    style = MaterialTheme.typography.bodySmall,
                    color = TroveInk2,
                )
                Spacer(Modifier.height(10.dp))
                Text("${ui.files.size} files in this library", style = MaterialTheme.typography.bodySmall, color = TroveMuted)
                if (ui.lastSummary != null) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "Last sync: pulled ${ui.lastSummary!!.blobsFromHub}, sent ${ui.lastSummary!!.blobsToHub}",
                        style = MaterialTheme.typography.bodySmall,
                        color = TroveMuted,
                    )
                }
            }
        }

        Card(
            shape = RoundedCornerShape(20.dp),
            colors = CardDefaults.cardColors(containerColor = TroveCard),
            modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp),
        ) {
            Column(Modifier.padding(16.dp)) {
                Text("Sharing", style = MaterialTheme.typography.titleMedium, color = TroveInk)
                Spacer(Modifier.height(6.dp))
                Text(
                    "From any app, tap Share and choose Trove (“Save to Trove”) to file a file here automatically.",
                    style = MaterialTheme.typography.bodySmall,
                    color = TroveInk2,
                )
            }
        }

        Card(
            shape = RoundedCornerShape(20.dp),
            colors = CardDefaults.cardColors(containerColor = TroveCard),
            modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp),
        ) {
            Column(Modifier.padding(16.dp)) {
                Text("Pairing", style = MaterialTheme.typography.titleMedium, color = TroveInk)
                Spacer(Modifier.height(6.dp))
                Text(
                    "Pair with a fresh QR code from Hub → Devices, or clear this vault and join a nearby device with its LAN pairing code.",
                    style = MaterialTheme.typography.bodySmall,
                    color = TroveInk2,
                )
                Spacer(Modifier.height(10.dp))
                OutlinedButton(
                    onClick = onRepair,
                    enabled = !ui.syncing,
                    modifier = Modifier.fillMaxWidth().height(44.dp),
                    shape = RoundedCornerShape(22.dp),
                ) {
                    Text("Re-pair this phone…", color = TroveInk, fontWeight = FontWeight.SemiBold)
                }
            }
        }

        Card(
            shape = RoundedCornerShape(20.dp),
            colors = CardDefaults.cardColors(containerColor = TroveCard),
            modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp),
        ) {
            Column(Modifier.padding(16.dp)) {
                Text("About", style = MaterialTheme.typography.titleMedium, color = TroveInk)
                Spacer(Modifier.height(6.dp))
                Text("Trove for Android 0.1.0 · shared Rust core ${coreVersion()}", style = MaterialTheme.typography.bodySmall, color = TroveMuted)
                Spacer(Modifier.height(4.dp))
                Text("Built with Jetpack Compose and a shared Rust core.", style = MaterialTheme.typography.bodySmall, color = TroveMuted)
            }
        }
        Spacer(Modifier.height(20.dp))
    }
}

// ───────────────────────────── shared bits ─────────────────────────────

private fun categoryLabel(category: Category): String = when (category) {
    Category.SCREENSHOTS -> "Screenshots"
    Category.PHOTOS -> "Photos"
    Category.DOCUMENTS -> "Documents"
    Category.MEDIA -> "Media"
    Category.ARCHIVES -> "Archives"
    Category.OTHER -> "Other"
}

private fun categoryIcon(category: Category): ImageVector = when (category) {
    Category.SCREENSHOTS, Category.PHOTOS -> Icons.Outlined.Image
    Category.DOCUMENTS -> Icons.Outlined.Description
    Category.MEDIA -> Icons.Outlined.Movie
    Category.ARCHIVES -> Icons.Outlined.Folder
    Category.OTHER -> Icons.Outlined.InsertDriveFile
}

private fun categoryBrush(category: Category): Brush = when (category) {
    Category.SCREENSHOTS -> Brush.linearGradient(listOf(Color(0xFFF7E1C8), Color(0xFFE9B77D)))
    Category.PHOTOS -> Brush.linearGradient(listOf(Color(0xFFDDEBE1), Color(0xFFA9C9B5)))
    Category.DOCUMENTS -> Brush.linearGradient(listOf(Color(0xFFE2EAF4), Color(0xFFB5CBE3)))
    Category.MEDIA -> Brush.linearGradient(listOf(Color(0xFFE7E1F5), Color(0xFFC5B8E6)))
    Category.ARCHIVES -> Brush.linearGradient(listOf(Color(0xFFF4E3D9), Color(0xFFE2BCA9)))
    Category.OTHER -> Brush.linearGradient(listOf(Color(0xFFEDE5D8), Color(0xFFD3C3AE)))
}

private fun categoryInk(category: Category): Color = when (category) {
    Category.SCREENSHOTS -> Color(0xFF7A3E08)
    Category.PHOTOS -> Color(0xFF2C5D43)
    Category.DOCUMENTS -> Color(0xFF2E5588)
    Category.MEDIA -> Color(0xFF554491)
    Category.ARCHIVES -> Color(0xFF8E3B41)
    Category.OTHER -> Color(0xFF5E5345)
}

private fun categoryBadgeColor(category: Category): Color = when (category) {
    Category.SCREENSHOTS -> Color(0xFFFBE7CD)
    Category.PHOTOS -> Color(0xFFE2EFE5)
    Category.DOCUMENTS -> Color(0xFFE4ECF5)
    Category.MEDIA -> Color(0xFFECE7F7)
    Category.ARCHIVES -> Color(0xFFF6E4E3)
    Category.OTHER -> Color(0xFFF0E8DA)
}

fun formatBytes(size: ULong): String {
    val bytes = size.toDouble()
    return when {
        bytes >= 1_073_741_824 -> String.format("%.2f GB", bytes / 1_073_741_824)
        bytes >= 1_048_576 -> String.format("%.1f MB", bytes / 1_048_576)
        bytes >= 1024 -> String.format("%.0f KB", bytes / 1024)
        else -> "${size} B"
    }
}


