import SwiftUI

struct ContentView: View {
  @ObservedObject var manager: WatchSessionManager
  @State private var dictatedText: String = ""

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 8) {
        HStack {
          Text("MAGPIE DECK")
            .font(.caption2.bold())
            .foregroundColor(.green)
          Spacer()
          Text("Q: \(manager.qMinDisplay)")
            .font(.caption2.monospacedDigit())
            .foregroundColor(.secondary)
        }

        if let ask = manager.pendingAsk {
          VStack(alignment: .leading, spacing: 6) {
            Text("\(ask.nd) · \(ask.ag)")
              .font(.caption2)
              .foregroundColor(.green)
            Text(ask.sm)
              .font(.footnote)
              .lineLimit(3)
            if ask.highRiskLocked {
              Text("HIGH RISK · Confirm on iPhone/PC")
                .font(.caption2)
                .foregroundColor(.red)
            } else {
              Button("Allow #\(ask.ft)") {
                manager.decide("allow-once")
              }
              .tint(.green)
            }
            Button("Deny", role: .destructive) {
              manager.decide("deny")
            }
          }
          .padding(8)
          .background(Color.black.opacity(0.45))
          .cornerRadius(10)
        } else {
          Text("Busy Agents: \(manager.busyCount)")
            .font(.footnote.monospacedDigit())
          TextField("Dictate Agent Prompt…", text: $dictatedText)
            .onSubmit {
              manager.sendVoicePrompt(dictatedText)
              dictatedText = ""
            }
        }
      }
      .padding(6)
    }
  }
}
