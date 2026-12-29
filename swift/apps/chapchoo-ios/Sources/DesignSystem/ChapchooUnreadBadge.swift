import SwiftUI

struct ChapchooUnreadBadge: View {
  let count: Int64
  var muted = false

  var body: some View {
    if count > 0 {
      Text(count, format: .number)
        .font(.caption2.weight(.semibold).monospacedDigit())
        .padding(.horizontal, ChapchooMetrics.smallSpacing / 2)
        .frame(minWidth: 20, minHeight: 20)
        .foregroundStyle(muted ? ChapchooTheme.quiet : ChapchooTheme.accentText)
        .background(muted ? ChapchooTheme.selected : ChapchooTheme.accentSoft, in: .capsule)
        .accessibilityLabel(Text("\(count) unread messages"))
        .accessibilityValue(muted ? Text("Notifications muted") : Text(verbatim: ""))
    }
  }
}
