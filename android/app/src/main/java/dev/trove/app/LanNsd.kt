package dev.trove.app

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Handler
import android.os.Looper

data class LanPeer(
    val serviceName: String,
    val deviceId: String,
    val name: String,
    val host: String,
    val port: Int,
    val vaultId: String,
) {
    val address: String get() = if (host.contains(":")) "[$host]:$port" else "$host:$port"
}

/**
 * mDNS/DNS-SD discovery + advertisement for `_trove._tcp.` using NsdManager.
 * TXT attributes carry only the vault id and device id (never file names).
 */
class LanNsd(context: Context, private val onPeers: (List<LanPeer>) -> Unit) {
    private val nsd = context.applicationContext.getSystemService(Context.NSD_SERVICE) as NsdManager
    private val mainHandler = Handler(Looper.getMainLooper())
    private val peers = linkedMapOf<String, LanPeer>()

    private var discoveryListener: NsdManager.DiscoveryListener? = null
    private var registrationListener: NsdManager.RegistrationListener? = null
    private var advertising = false

    fun startDiscovery() {
        if (discoveryListener != null) return
        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(regType: String) {}
            override fun onServiceFound(service: NsdServiceInfo) {
                if (service.serviceType?.startsWith("_trove._tcp") != true) return
                resolve(service)
            }

            override fun onServiceLost(service: NsdServiceInfo) {
                mainHandler.post {
                    peers.remove(service.serviceName)
                    onPeers(peers.values.toList())
                }
            }

            override fun onDiscoveryStopped(serviceType: String) {}
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                mainHandler.post { discoveryListener = null }
            }

            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
        }
        discoveryListener = listener
        try {
            nsd.discoverServices("_trove._tcp.", NsdManager.PROTOCOL_DNS_SD, listener)
        } catch (_: Exception) {
            discoveryListener = null
        }
    }

    @Suppress("DEPRECATION")
    private fun resolve(service: NsdServiceInfo) {
        try {
            nsd.resolveService(
                service,
                object : NsdManager.ResolveListener {
                    override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {}

                    override fun onServiceResolved(serviceInfo: NsdServiceInfo) {
                        val vaultId = txtValue(serviceInfo, "vault")
                        val deviceId = txtValue(serviceInfo, "device")
                        val host = serviceInfo.host?.hostAddress ?: return
                        if (deviceId.isEmpty() || serviceInfo.port <= 0) return
                        val peer = LanPeer(
                            serviceName = serviceInfo.serviceName,
                            deviceId = deviceId,
                            name = serviceInfo.serviceName,
                            host = host,
                            port = serviceInfo.port,
                            vaultId = vaultId,
                        )
                        mainHandler.post {
                            peers[serviceInfo.serviceName] = peer
                            onPeers(peers.values.toList())
                        }
                    }
                },
            )
        } catch (_: Exception) {
        }
    }

    private fun txtValue(info: NsdServiceInfo, key: String): String {
        val raw = try {
            info.attributes?.get(key)
        } catch (_: Exception) {
            null
        } ?: return ""
        return String(raw, Charsets.UTF_8)
    }

    fun startAdvertising(serviceName: String, port: Int, vaultId: String, deviceId: String) {
        stopAdvertising()
        val info = NsdServiceInfo().apply {
            this.serviceName = serviceName
            this.serviceType = "_trove._tcp."
            this.port = port
            try {
                setAttribute("vault", vaultId)
                setAttribute("device", deviceId)
            } catch (_: Exception) {
            }
        }
        val listener = object : NsdManager.RegistrationListener {
            override fun onServiceRegistered(serviceInfo: NsdServiceInfo) {}
            override fun onRegistrationFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {
                mainHandler.post { advertising = false }
            }

            override fun onServiceUnregistered(serviceInfo: NsdServiceInfo) {}
            override fun onUnregistrationFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {}
        }
        registrationListener = listener
        try {
            nsd.registerService(info, NsdManager.PROTOCOL_DNS_SD, listener)
            advertising = true
        } catch (_: Exception) {
            registrationListener = null
            advertising = false
        }
    }

    fun stopAdvertising() {
        val listener = registrationListener ?: return
        registrationListener = null
        advertising = false
        try {
            nsd.unregisterService(listener)
        } catch (_: Exception) {
        }
    }

    fun stopDiscovery() {
        val listener = discoveryListener ?: return
        discoveryListener = null
        try {
            nsd.stopServiceDiscovery(listener)
        } catch (_: Exception) {
        }
    }

    fun stopAll() {
        stopDiscovery()
        stopAdvertising()
        peers.clear()
        mainHandler.post { onPeers(emptyList()) }
    }
}
