import SwiftUI

@main
struct MagpieWatchApp: App {
    @State private var busyCount: Int = 0
    @State private var quotaMinPct: Double = 100
    @State private var summary: String = "All agents quiet"
    @State private var riskRank: Int = 0

    var body: some Scene {
        WindowGroup {
            VStack(alignment: .leading, spacing: 8) {
                Text("Magpie Deck")
                    .font(.headline)
                Text("\(busyCount) busy · \(Int(quotaMinPct))%")
                    .font(.caption)
                    .foregroundColor(.cyan)
                Text(summary)
                    .font(.footnote)
                if riskRank < 2 {
                    Button("Allow") {}
                        .tint(.green)
                } else {
                    Text("High risk: verify on iPhone")
                        .font(.caption2)
                        .foregroundColor(.red)
                }
                Button("Deny") {}
                    .tint(.red)
            }
            .padding()
        }
    }
}
