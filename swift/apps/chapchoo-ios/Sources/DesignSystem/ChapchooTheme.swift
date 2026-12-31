import SwiftUI

enum ChapchooTheme {
  static let canvas = Color(.chapchooCanvas)
  static let ink = Color(.chapchooInk)
  static let accent = Color(.chapchooAccent)
  static let linkText = Color(.chapchooLinkText)
  static let linkUnderline = Color(.chapchooLinkUnderline)
  static let accentText = Color(.chapchooAccentText)
  static let surfaceWarm = Color(.chapchooSurfaceWarm)
  static let selected = Color(.chapchooSelected)
  static let quiet = Color(.chapchooSecondary)
  static let border = Color(.chapchooBorder)
  static let navigation = Color(.chapchooNavigation)
  static let surface = Color(.chapchooSurface)
  static let overlay = Color(.chapchooOverlay)
  static let onAccent = Color(.chapchooOnAccent)
  static let accentSoft = Color(.chapchooAccentSoft)
  static let borderStrong = Color(.chapchooBorderStrong)
  static let muted = Color(.chapchooMuted)
  static let success = Color(.chapchooSuccess)
  static let warning = Color(.chapchooWarning)
  static let warningSoft = Color(.chapchooWarningSoft)
  static let danger = Color(.chapchooDanger)
  static let dangerSoft = Color(.chapchooDangerSoft)

  static let contentPadding = ChapchooMetrics.largeSpacing
  static let sheetInset = ChapchooMetrics.largeSpacing
  static let sheetFormWidth: CGFloat = 600
  static let contentSpacing = ChapchooMetrics.extraLargeSpacing
  static let mascotSide: CGFloat = 96
}

extension View {
  func chapchooCanvas() -> some View {
    scrollContentBackground(.hidden)
      .background(ChapchooTheme.canvas.ignoresSafeArea())
      .foregroundStyle(ChapchooTheme.ink)
      .toolbarBackground(.hidden, for: .navigationBar)
  }
}
