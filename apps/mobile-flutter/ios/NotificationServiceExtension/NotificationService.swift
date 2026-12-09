import UserNotifications
import Foundation
import CryptoKit

/// Pinned-TLS delegate verifying exact leaf X.509 DER SHA-256 fingerprint before trusting WSS pull.
private final class PinnedWssDelegate: NSObject, URLSessionDelegate {
  private let expectedPinHex: String

  init(expectedPinHex: String) {
    self.expectedPinHex = expectedPinHex.lowercased()
  }

  func urlSession(
    _ session: URLSession,
    didReceive challenge: URLAuthenticationChallenge,
    completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
  ) {
    guard challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
          let trust = challenge.protectionSpace.serverTrust,
          let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate],
          let leaf = chain.first else {
      completionHandler(.cancelAuthenticationChallenge, nil)
      return
    }
    let der = SecCertificateCopyData(leaf) as Data
    let digest = SHA256.hash(data: der)
    let actualHex = digest.map { String(format: "%02x", $0) }.joined()
    if actualHex == expectedPinHex {
      completionHandler(.useCredential, URLCredential(trust: trust))
    } else {
      completionHandler(.cancelAuthenticationChallenge, nil)
    }
  }
}

/// iOS NotificationServiceExtension:
/// Receives ONLY a zero-body wake trigger (`magpieEnvId` without code, commands, or paths),
/// then connects over Tailscale/LAN pinned WSS during the extension window to hydrate summary.
final class NotificationService: UNNotificationServiceExtension {
  private var contentHandler: ((UNNotificationContent) -> Void)?
  private var bestAttemptContent: UNMutableNotificationContent?

  override func didReceive(
    _ request: UNNotificationRequest,
    withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
  ) {
    self.contentHandler = contentHandler
    let attempt = (request.content.mutableCopy() as? UNMutableNotificationContent) ?? UNMutableNotificationContent()
    self.bestAttemptContent = attempt

    let userInfo = request.content.userInfo
    guard let wakeEnvId = userInfo["magpieEnvId"] as? String, !wakeEnvId.isEmpty else {
      contentHandler(attempt)
      return
    }

    let defaults = UserDefaults(suiteName: "group.top.hongmaple.magpiedeck")
    let wssUrlStr = defaults?.string(forKey: "wss_\(wakeEnvId)")
    let tlsPin = defaults?.string(forKey: "pin_\(wakeEnvId)")

    if let urlStr = wssUrlStr, let url = URL(string: urlStr), urlStr.hasPrefix("wss://"),
       let pin = tlsPin, !pin.isEmpty {
      let delegate = PinnedWssDelegate(expectedPinHex: pin)
      let session = URLSession(configuration: .ephemeral, delegate: delegate, delegateQueue: nil)
      let task = session.webSocketTask(with: url)
      task.resume()
      task.receive { result in
        if case .success(.string(text)) = result,
           let data = text.data(using: .utf8),
           let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let hostLabel = obj["hostLabel"] as? String {
          attempt.title = "Magpie Deck · \(hostLabel)"
          attempt.body = "WSS challenge verified on \(hostLabel) — open to review."
        } else {
          attempt.title = "Magpie Deck · \(wakeEnvId)"
          attempt.body = "Pending Agent ask waiting on Tailscale host — open app to inspect."
        }
        task.cancel(with: .goingAway, reason: nil)
        attempt.sound = .default
        contentHandler(attempt)
      }
      return
    }

    attempt.title = "Magpie Deck · \(wakeEnvId)"
    attempt.body = "Pending Agent ask waiting on Tailscale host — open app to inspect."
    attempt.sound = .default
    contentHandler(attempt)
  }

  override func serviceExtensionTimeWillExpire() {
    if let contentHandler = contentHandler, let bestAttemptContent = bestAttemptContent {
      contentHandler(bestAttemptContent)
    }
  }
}
