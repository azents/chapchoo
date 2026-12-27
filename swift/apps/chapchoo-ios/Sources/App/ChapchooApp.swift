import SwiftUI

@main
struct ChapchooApp: App {
  var body: some Scene {
    WindowGroup {
      ClientRootView()
        .background(KeyboardDismissal().allowsHitTesting(false))
    }
  }
}
