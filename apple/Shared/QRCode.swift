import CoreImage
import Foundation

#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// Generates QR code images for LAN pairing codes (and any other short text).
enum QRCode {
    private static let context = CIContext()

    static func cgImage(from string: String, scale: CGFloat = 8) -> CGImage? {
        guard let filter = CIFilter(name: "CIQRCodeGenerator") else { return nil }
        filter.setValue(Data(string.utf8), forKey: "inputMessage")
        filter.setValue("M", forKey: "inputCorrectionLevel")
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
        return context.createCGImage(scaled, from: scaled.extent)
    }

    #if canImport(UIKit)
    static func image(from string: String) -> UIImage? {
        guard let cg = cgImage(from: string) else { return nil }
        return UIImage(cgImage: cg)
    }
    #else
    static func image(from string: String) -> NSImage? {
        guard let cg = cgImage(from: string) else { return nil }
        return NSImage(cgImage: cg, size: NSSize(width: cg.width, height: cg.height))
    }
    #endif
}
