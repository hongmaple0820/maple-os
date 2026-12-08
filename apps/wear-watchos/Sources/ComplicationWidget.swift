import WidgetKit
import SwiftUI

struct MagpieQuotaEntry: TimelineEntry {
    let date: Date
    let busyCount: Int
    let quotaMinPct: Double
}

struct ComplicationWidgetView: View {
    var entry: MagpieQuotaEntry

    var body: some View {
        Gauge(value: min(max(entry.quotaMinPct, 0), 100), in: 0...100) {
            Text("AI")
        } currentValueLabel: {
            Text("\(Int(entry.quotaMinPct))%")
        }
        .gaugeStyle(.accessoryCircular)
    }
}
