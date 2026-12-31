import Darwin
import Foundation

struct LanPeer: Identifiable, Hashable {
    let id: String
    var serviceName: String
    var deviceId: String
    var name: String
    var host: String
    var port: Int
    var vaultId: String

    var address: String {
        host.contains(":") ? "[\(host)]:\(port)" : "\(host):\(port)"
    }
}

/// Bonjour/mDNS discovery on `_trove._tcp`. Only the vault id and device id
/// are advertised in TXT (never file names); the UI matches the vault id and
/// the trusted-device roster before offering a sync.
final class LanDiscovery: NSObject, NetServiceBrowserDelegate, NetServiceDelegate {
    var onPeers: (([LanPeer]) -> Void)?
    private let browser = NetServiceBrowser()
    private var services: [String: NetService] = [:]
    private var peers: [LanPeer] = []
    private var started = false

    func start() {
        guard !started else { return }
        started = true
        browser.delegate = self
        browser.searchForServices(ofType: "_trove._tcp.", inDomain: "local.")
    }

    func stop() {
        browser.stop()
        services.removeAll()
        peers.removeAll()
        onPeers?([])
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didFind service: NetService, moreComing: Bool) {
        let key = "\(service.name)|\(service.type)|\(service.domain)"
        services[key] = service
        service.delegate = self
        service.resolve(withTimeout: 5)
    }

    func netServiceBrowser(_ browser: NetServiceBrowser, didRemove service: NetService, moreComing: Bool) {
        let key = "\(service.name)|\(service.type)|\(service.domain)"
        services.removeValue(forKey: key)
        peers.removeAll { $0.serviceName == service.name }
        onPeers?(peers)
    }

    func netServiceDidResolveAddress(_ sender: NetService) {
        let txtData = sender.txtRecordData()
        let txt: [String: Data] = txtData.flatMap { NetService.dictionary(fromTXTRecord: $0) } ?? [:]
        let vaultId = txt["vault"].flatMap { String(data: $0, encoding: .utf8) } ?? ""
        let deviceId = txt["device"].flatMap { String(data: $0, encoding: .utf8) } ?? ""
        guard !deviceId.isEmpty, sender.port > 0 else { return }
        guard let host = Self.hostAddress(from: sender) ?? sender.hostName?.trimmingCharacters(in: CharacterSet(charactersIn: ".")) else {
            return
        }
        let peer = LanPeer(
            id: deviceId,
            serviceName: sender.name,
            deviceId: deviceId,
            name: sender.name,
            host: host,
            port: sender.port,
            vaultId: vaultId
        )
        peers.removeAll { $0.serviceName == sender.name || $0.deviceId == deviceId }
        peers.append(peer)
        onPeers?(peers)
    }

    func netService(_ sender: NetService, didNotResolve errorDict: [String: NSNumber]) {
        let key = "\(sender.name)|\(sender.type)|\(sender.domain)"
        services.removeValue(forKey: key)
    }

    private static func hostAddress(from service: NetService) -> String? {
        for data in service.addresses ?? [] {
            if let value = addressString(data) {
                return value
            }
        }
        return nil
    }

    private static func addressString(_ data: Data) -> String? {
        var host: String?
        data.withUnsafeBytes { raw in
            guard let base = raw.baseAddress else { return }
            let family = base.assumingMemoryBound(to: sockaddr.self).pointee.sa_family
            if family == sa_family_t(AF_INET) {
                let address = base.assumingMemoryBound(to: sockaddr_in.self).pointee
                var sin = address.sin_addr
                var buffer = [CChar](repeating: 0, count: Int(INET_ADDRSTRLEN))
                if inet_ntop(AF_INET, &sin, &buffer, socklen_t(INET_ADDRSTRLEN)) != nil {
                    host = String(cString: buffer)
                }
            } else if family == sa_family_t(AF_INET6) {
                let address = base.assumingMemoryBound(to: sockaddr_in6.self).pointee
                var sin6 = address.sin6_addr
                var buffer = [CChar](repeating: 0, count: Int(INET6_ADDRSTRLEN))
                if inet_ntop(AF_INET6, &sin6, &buffer, socklen_t(INET6_ADDRSTRLEN)) != nil {
                    host = String(cString: buffer)
                }
            }
        }
        return host
    }
}

/// Publishes `_trove._tcp` for this Mac while the LAN listener is running.
final class LanAdvertiser: NSObject, NetServiceDelegate {
    private var service: NetService?

    func start(name: String, port: UInt16, vaultId: String, deviceId: String) {
        stop()
        let service = NetService(
            domain: "local.",
            type: "_trove._tcp.",
            name: name,
            port: Int32(port)
        )
        let txt = [
            "vault": Data(vaultId.utf8),
            "device": Data(deviceId.utf8),
        ]
        service.setTXTRecord(NetService.data(fromTXTRecord: txt))
        service.delegate = self
        service.publish()
        self.service = service
    }

    func stop() {
        service?.stop()
        service = nil
    }

    func netServiceDidPublish(_ sender: NetService) {}

    func netService(_ sender: NetService, didNotPublish errorDict: [String: NSNumber]) {}
}
