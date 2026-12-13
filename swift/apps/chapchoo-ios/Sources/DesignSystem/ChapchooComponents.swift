import SwiftUI

struct AgentColors {
  let surface: Color
  let ink: Color
  let border: Color
  let swatch: Color

  init(_ palette: String) {
    let supported = ["butter", "sage", "apricot", "teal", "lilac", "rose"]
    let key = supported.contains(palette) ? palette : "butter"
    surface = Color("AgentPalette-\(key)-surface")
    ink = Color("AgentPalette-\(key)-ink")
    border = Color("AgentPalette-\(key)-border")
    swatch = Color("AgentPalette-\(key)-swatch")
  }
}

struct ChapchooActionStyle: ButtonStyle {
  enum Emphasis: Equatable {
    case primary
    case secondary
    case quiet
  }

  var emphasis: Emphasis = .primary
  var palette: AgentColors?
  @Environment(\.isEnabled) private var isEnabled

  func makeBody(configuration: Configuration) -> some View {
    configuration.label
      .font(.body.weight(.medium))
      .foregroundStyle(isEnabled ? ink : ChapchooTheme.muted)
      .padding(.horizontal, ChapchooMetrics.mediumSpacing)
      .padding(.vertical, ChapchooMetrics.smallSpacing)
      .frame(minHeight: ChapchooMetrics.touchTarget)
      .background(fill, in: .rect(cornerRadius: ChapchooMetrics.controlRadius))
      .overlay {
        if emphasis == .secondary {
          RoundedRectangle(cornerRadius: ChapchooMetrics.controlRadius)
            .strokeBorder(ChapchooTheme.border)
        }
      }
      .contentShape(.rect)
      .opacity(configuration.isPressed ? 0.72 : 1)
  }

  private var ink: Color {
    switch emphasis {
    case .primary: ChapchooTheme.onAccent
    case .secondary: ChapchooTheme.ink
    case .quiet: palette?.ink ?? ChapchooTheme.accentText
    }
  }

  private var fill: Color {
    switch emphasis {
    case .primary: isEnabled ? palette?.swatch ?? ChapchooTheme.accent : ChapchooTheme.selected
    case .secondary: ChapchooTheme.surface
    case .quiet: .clear
    }
  }
}

struct ChapchooLoading: View {
  private let title: LocalizedStringKey

  init(_ title: LocalizedStringKey) {
    self.title = title
  }

  var body: some View {
    ProgressView(title)
      .multilineTextAlignment(.center)
      .frame(maxWidth: .infinity)
  }
}

struct ChapchooNotice: View {
  let message: String
  var warning = false

  var body: some View {
    Label(message, systemImage: warning ? "exclamationmark.triangle" : "exclamationmark.circle")
      .font(.subheadline)
      .foregroundStyle(warning ? ChapchooTheme.warning : ChapchooTheme.danger)
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(ChapchooMetrics.mediumSpacing)
      .background(
        warning ? ChapchooTheme.warningSoft : ChapchooTheme.dangerSoft,
        in: .rect(cornerRadius: ChapchooMetrics.controlRadius))
  }
}

extension View {
  func chapchooCard(
    fill: Color = ChapchooTheme.surface, border: Color = ChapchooTheme.border,
    radius: CGFloat = ChapchooMetrics.surfaceRadius
  ) -> some View {
    background(fill, in: .rect(cornerRadius: radius))
      .overlay {
        RoundedRectangle(cornerRadius: radius).strokeBorder(border).allowsHitTesting(false)
      }
  }

  func chapchooField() -> some View {
    textFieldStyle(.plain)
      .padding(.horizontal, ChapchooMetrics.mediumSpacing)
      .padding(.vertical, ChapchooMetrics.smallSpacing)
      .frame(minHeight: ChapchooMetrics.touchTarget)
      .chapchooCard(fill: ChapchooTheme.surfaceWarm, radius: ChapchooMetrics.controlRadius)
  }

  func chapchooSheet() -> some View {
    presentationBackground(ChapchooTheme.overlay)
  }
}

struct ChapchooSheetBody<Content: View>: View {
  var maxWidth: CGFloat = ChapchooTheme.sheetFormWidth
  @ViewBuilder let content: Content

  var body: some View {
    ScrollView {
      content
        .frame(maxWidth: maxWidth)
        .frame(maxWidth: .infinity)
        .padding(ChapchooTheme.sheetInset)
    }
    .chapchooCanvas()
  }
}

struct ChapchooSheetForm<Content: View>: View {
  @ViewBuilder let content: Content

  var body: some View {
    Form { content }
      .contentMargins(.horizontal, ChapchooTheme.sheetInset, for: .scrollContent)
      .listSectionSpacing(ChapchooTheme.sheetInset)
      .chapchooCanvas()
  }
}
