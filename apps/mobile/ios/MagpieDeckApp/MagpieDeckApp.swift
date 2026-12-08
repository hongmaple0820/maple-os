import SwiftUI
import MagpieWatchCore

@main
struct MagpieDeckApp: App {
    private let watchBridge = MagpieWatchConnectivityBridge()

    var body: some Scene {
        WindowGroup {
            VStack(spacing: 12) {
                Text("鹊枢 · Magpie Deck")
                    .font(.headline)
                Text("Connected via Tailscale / LAN mDNS Mesh")
                    .font(.caption)
                    .foregroundColor(.secondary)
            }
            .padding()
        }
    }
}
