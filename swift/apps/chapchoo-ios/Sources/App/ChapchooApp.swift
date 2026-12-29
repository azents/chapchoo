import SwiftUI

@main
struct ChapchooApp: App {
  @UIApplicationDelegateAdaptor(PushAppDelegate.self) private var delegate

  var body: some Scene {
    WindowGroup {
      ClientRootView()
        .environment(delegate.push)
        .background(KeyboardDismissal().allowsHitTesting(false))
    }
  }
}
