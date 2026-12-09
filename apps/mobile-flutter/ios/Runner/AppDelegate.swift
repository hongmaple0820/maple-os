import UIKit
import Flutter

@main
@objc class AppDelegate: FlutterAppDelegate {
  private var watchBridge: WatchBridge?

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    if let controller = window?.rootViewController as? FlutterViewController {
      watchBridge = WatchBridge(messenger: controller.binaryMessenger)

      let keepAlive = FlutterMethodChannel(
        name: "magpie.deck/keepalive",
        binaryMessenger: controller.binaryMessenger
      )
      keepAlive.setMethodCallHandler { call, result in
        switch call.method {
        case "setKeepAlive":
          // Honest iOS policy: OS suspends background WebSockets after ~10-30s;
          // direct WSS runs while foregrounded, lock-screen relies on IM / zero-body wake push.
          result(false)
        default:
          result(FlutterMethodNotImplemented)
        }
      }

      let wearable = FlutterMethodChannel(
        name: "magpie.deck/wearable",
        binaryMessenger: controller.binaryMessenger
      )
      wearable.setMethodCallHandler { call, result in
        switch call.method {
        case "playHaptic":
          let generator = UINotificationFeedbackGenerator()
          generator.notificationOccurred(.warning)
          result(true)
        case "capabilities":
          result([
            "tier1a": true,
            "tier1b": false,
            "tier2WatchOS": true,
            "iosLockScreenMode": "foreground-wss-or-wake-push",
          ])
        default:
          result(true)
        }
      }
    }
    GeneratedPluginRegistrant.register(with: self)
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }
}
