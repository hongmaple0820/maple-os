import SwiftUI

@main
struct MagpieWatchApp: App {
  @StateObject private var sessionManager = WatchSessionManager()

  var body: some Scene {
    WindowGroup {
      ContentView(manager: sessionManager)
    }
  }
}
