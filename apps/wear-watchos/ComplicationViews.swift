import SwiftUI
import WidgetKit

struct MagpieComplicationEntry: TimelineEntry {
  let date: Date
  let busyCount: Int
  let quotaPercentKnown: Int?
}

struct MagpieCircularComplicationView: View {
  let entry: MagpieComplicationEntry

  var body: some View {
    ZStack {
      if let pct = entry.quotaPercentKnown {
        Gauge(value: Double(pct), in: 0...100) {
          Text("\(entry.busyCount)")
        }
        .gaugeStyle(.accessoryCircularCapacity)
      } else {
        VStack(spacing: 1) {
          Text("\(entry.busyCount)")
            .font(.caption.bold())
          Text("—")
            .font(.caption2)
        }
      }
    }
  }
}
