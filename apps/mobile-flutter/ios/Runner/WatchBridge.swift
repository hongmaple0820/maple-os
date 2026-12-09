import Foundation
import WatchConnectivity
import Flutter

#if canImport(ActivityKit)
import ActivityKit

@available(iOS 16.2, *)
struct MagpieAskActivityAttributes: ActivityAttributes {
  public struct ContentState: Codable, Hashable {
    var busyCount: Int
    var qMinDisplay: String
    var hostLabel: String
    var askSummary: String
    var highRiskLocked: Bool
  }

  var activityTag: String
}
#endif

/// Tier-2 Apple Watch & iOS Live Activity bridge over `WatchConnectivity` (`WCSession`) and `ActivityKit`.
final class WatchBridge: NSObject, WCSessionDelegate {
  private let channel: FlutterMethodChannel

  init(messenger: FlutterBinaryMessenger) {
    self.channel = FlutterMethodChannel(name: "magpie.deck/watchos", binaryMessenger: messenger)
    super.init()
    if WCSession.isSupported() {
      let session = WCSession.default
      session.delegate = self
      session.activate()
    }
    self.channel.setMethodCallHandler { [weak self] call, result in
      switch call.method {
      case "sendFrame":
        guard let args = call.arguments as? [String: Any],
              let frameJson = args["frameJson"] as? String else {
          result(["ok": false, "error": "MISSING_FRAME"])
          return
        }
        result(self?.dispatchFrameToWatch(frameJson) ?? ["ok": false])
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }

  private func dispatchFrameToWatch(_ frameJson: String) -> [String: Any] {
    let bytes = frameJson.utf8.count
    if bytes > 512 {
      return ["ok": false, "error": "FRAME_EXCEEDS_512B", "bytes": bytes]
    }
    syncLiveActivity(from: frameJson)
    guard WCSession.isSupported(), WCSession.default.activationState == .activated else {
      return ["ok": false, "tier": "tier-1-fallback", "reason": "WCSESSION_NOT_ACTIVATED", "bytes": bytes]
    }
    let payload: [String: Any] = ["type": "wear-frame", "frameJson": frameJson]
    try? WCSession.default.updateApplicationContext(payload)
    if WCSession.default.isReachable {
      WCSession.default.sendMessage(payload, replyHandler: nil, errorHandler: nil)
    }
    return ["ok": true, "tier": "tier-2-watchos", "bytes": bytes]
  }

  private func syncLiveActivity(from frameJson: String) {
    #if canImport(ActivityKit)
    if #available(iOS 16.2, *),
       let data = frameJson.data(using: .utf8),
       let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
      let busy = obj["busy"] as? Int ?? 0
      let qMin = obj["qMin"] as? Int ?? 255
      let qDisplay = qMin == 255 ? "—" : "\(min(100, max(0, qMin)))%"
      let ask = obj["ask"] as? [String: Any]
      let hostLabel = ask?["nd"] as? String ?? "PC"
      let askSummary = ask?["sm"] as? String ?? ""
      let highRisk = (ask?["rk"] as? Int ?? 0) >= 2
      let contentState = MagpieAskActivityAttributes.ContentState(
        busyCount: busy,
        qMinDisplay: qDisplay,
        hostLabel: hostLabel,
        askSummary: askSummary,
        highRiskLocked: highRisk
      )
      Task {
        if ask != nil || busy > 0 {
          if let existing = Activity<MagpieAskActivityAttributes>.activities.first {
            await existing.update(using: contentState)
          } else if ActivityAuthorizationInfo().areActivitiesEnabled {
            let attrs = MagpieAskActivityAttributes(activityTag: "magpie-deck-live")
            _ = try? Activity.request(attributes: attrs, contentState: contentState, pushType: nil)
          }
        } else {
          for activity in Activity<MagpieAskActivityAttributes>.activities {
            await activity.end(dismissalPolicy: .immediate)
          }
        }
      }
    }
    #endif
  }

  func session(_ session: WCSession, activationDidCompleteWith activationState: WCSessionActivationState, error: Error?) {}
  func sessionDidBecomeInactive(_ session: WCSession) {}
  func sessionDidDeactivate(_ session: WCSession) { session.activate() }

  func session(_ session: WCSession, didReceiveMessage message: [String: Any]) {
    DispatchQueue.main.async { [weak self] in
      self?.channel.invokeMethod("onWatchAction", arguments: message)
    }
  }

  func session(_ session: WCSession, didReceiveUserInfo userInfo: [String: Any] = [:]) {
    DispatchQueue.main.async { [weak self] in
      self?.channel.invokeMethod("onWatchAction", arguments: userInfo)
    }
  }
}
