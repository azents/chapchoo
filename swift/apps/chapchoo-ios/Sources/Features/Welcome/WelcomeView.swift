import SwiftUI

struct WelcomeView: View {
  var body: some View {
    GeometryReader { geometry in
      ScrollView {
        VStack(spacing: ChapchooTheme.contentSpacing) {
          Image(.chapchooMascot)
            .resizable()
            .scaledToFit()
            .frame(width: ChapchooTheme.mascotSide, height: ChapchooTheme.mascotSide)
            .accessibilityHidden(true)

          Text("Hello, world!")
            .font(.largeTitle.weight(.semibold))
            .multilineTextAlignment(.center)
            .foregroundStyle(ChapchooTheme.ink)
            .accessibilityAddTraits(.isHeader)
            .accessibilityIdentifier("welcome-title")
        }
        .padding(ChapchooTheme.contentPadding)
        .frame(maxWidth: .infinity, minHeight: geometry.size.height)
      }
    }
    .background(ChapchooTheme.canvas.ignoresSafeArea())
  }
}
