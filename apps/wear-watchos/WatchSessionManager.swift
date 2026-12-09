import Foundation
import WatchConnectivity
import WatchKit

struct WatchAsk: Codable, Equatable {
  let id: String
  let ft: Int
  let nd: String
  let ag: String
  let rk: Int
  let sm: String

  var highRiskLocked: Bool { rk >= 2 }
}

struct WatchCompactFrame: Codable {
  let v: Int
  let ts: Int
  let busy: Int
  let qMin: Int
  let ask: WatchAsk?
}

final class WatchSessionManager: NSObject, ObservableObject, WCSessionDelegate {
  @Published var busyCount: Int = 0
  @Published var qMinDisplay: String = "—"
  @Published var pendingAsk: WatchAsk? = nil

  override init() {
    super.init()
    if WCSession.isSupported() {
      let s = WCSession.default
      s.delegate = self
      s.activate()
    }
  }

  func playHaptic(_ waveform: String) {
    let type: WKHapticType = switch waveform {
    case "high-risk-or-low-quota": .failure
    case "pending-normal-ask": .notification
    case "paper-plane-collab": .click
    default: .success
    }
    WKInterfaceDevice.current().play(type)
  }

  private func transmitToPhone(_ payload: [String: Any]) {
    guard WCSession.isSupported(), WCSession.default.activationState == .activated else {
      return
    }
    if WCSession.default.isReachable {
      WCSession.default.sendMessage(payload, replyHandler: nil, errorHandler: { _ in
        WCSession.default.transferUserInfo(payload)
      })
    } else {
      WCSession.default.transferUserInfo(payload)
    }
  }

  func decide(_ action: String) {
    guard let ask = pendingAsk else { return }
    if action != "deny" && ask.highRiskLocked { return }
    let payload: [String: Any] = [
      "type": "wear-decide",
      "channel": "wearable",
      "askId": ask.id,
      "fenceToken": ask.ft,
      "action": action == "deny" ? "deny" : "allow-once",
    ]
    transmitToPhone(payload)
    playHaptic("task-completed")
    pendingAsk = nil
  }

  func sendVoicePrompt(_ promptText: String) {
    let clean = promptText.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !clean.isEmpty else { return }
    transmitToPhone(["type": "watch-voice-prompt", "text": clean])
    playHaptic("paper-plane-collab")
  }

  private func applyFrameJson(_ raw: String) {
    guard raw.utf8.count <= 512,
          let data = raw.data(using: .utf8),
          let decoded = try? JSONDecoder().decode(WatchCompactFrame.self, from: data) else {
      return
    }
    DispatchQueue.main.async {
      self.busyCount = decoded.busy
      self.qMinDisplay = decoded.qMin == 255 ? "—" : "\(min(100, max(0, decoded.qMin)))%"
      self.pendingAsk = decoded.ask
      if let ask = decoded.ask {
        self.playHaptic(ask.highRiskLocked ? "high-risk-or-low-quota" : "pending-normal-ask")
      }
    }
  }

  func session(_ session: WCSession, activationDidCompleteWith activationState: WCSessionActivationState, error: Error?) {}

  func session(_ session: WCSession, didReceiveApplicationContext applicationContext: [String: Any]) {
    if let json = applicationContext["frameJson"] as? String {
      applyFrameJson(json)
    }
  }

  func session(_ session: WCSession, didReceiveMessage message: [String: Any]) {
    if let json = message["frameJson"] as? String {
      applyFrameJson(json)
    }
  }
}
