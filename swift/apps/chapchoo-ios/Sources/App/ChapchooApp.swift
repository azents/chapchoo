import SwiftUI

@main
struct ChapchooApp: App {
  var body: some Scene {
    WindowGroup {
      NavigationStack {
        WelcomeView()
          .navigationTitle("Chapchoo")
          .navigationBarTitleDisplayMode(.inline)
      }
      .tint(ChapchooTheme.accent)
    }
  }
}
