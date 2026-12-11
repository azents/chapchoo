import SwiftUI

enum ChapchooTheme {
  static let canvas = Color(.chapchooCanvas)
  static let ink = Color(.chapchooInk)
  static let accent = Color(.chapchooAccent)
  static let accentText = Color(.chapchooAccentText)
  static let surfaceWarm = Color(.chapchooSurfaceWarm)
  static let selected = Color(.chapchooSelected)
  static let quiet = Color(.chapchooSecondary)
  static let border = Color(.chapchooBorder)

  static let contentPadding = ChapchooMetrics.largeSpacing
  static let contentSpacing = ChapchooMetrics.extraLargeSpacing
  static let mascotSide: CGFloat = 96
}

extension View {
  func chapchooCanvas() -> some View {
    scrollContentBackground(.hidden)
      .background(ChapchooTheme.canvas.ignoresSafeArea())
      .foregroundStyle(ChapchooTheme.ink)
  }
}
