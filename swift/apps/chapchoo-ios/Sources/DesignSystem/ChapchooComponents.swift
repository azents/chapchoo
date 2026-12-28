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

extension AgentColors {
  func floatingSurface<S: InsettableShape>(in shape: S) -> some View {
    ChapchooFloatingSurface(palette: self, shape: shape)
  }
}

private struct ChapchooFloatingSurface<S: InsettableShape>: View {
  let palette: AgentColors
  let shape: S
  @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

  var body: some View {
    ZStack {
      if reduceTransparency {
        shape.fill(palette.surface)
      } else {
        if #available(iOS 26, *) {
          Color.clear.glassEffect(.clear, in: shape)
        } else {
          FloatingBackdrop().clipShape(shape)
        }
        shape.fill(palette.surface.opacity(0.34))
      }
      shape.strokeBorder(palette.border)
        .shadow(color: palette.ink.opacity(0.04), radius: 8, y: 2)
      shape.inset(by: 1).stroke(ChapchooTheme.surface.opacity(0.65), lineWidth: 1)
        .mask(alignment: .top) { Rectangle().frame(height: 2) }
    }
    .allowsHitTesting(false)
  }
}

// UIKit exposes material intensity rather than the web backdrop's CSS blur radius.
// Interpolate the effect itself so the underlying text blurs without dimming the label.
private struct FloatingBackdrop: UIViewRepresentable {
  final class BackdropView: UIVisualEffectView {
    private var animator: UIViewPropertyAnimator?

    override func didMoveToWindow() {
      super.didMoveToWindow()
      animator?.stopAnimation(true)
      animator = nil
      effect = nil
      guard window != nil else { return }
      let blur = UIViewPropertyAnimator(duration: 1, curve: .linear) { [weak self] in
        self?.effect = UIBlurEffect(style: .systemUltraThinMaterial)
      }
      blur.pausesOnCompletion = true
      blur.fractionComplete = 0.22
      animator = blur
    }
  }

  func makeUIView(context: Context) -> BackdropView { BackdropView(effect: nil) }
  func updateUIView(_ uiView: BackdropView, context: Context) {}
}

struct ChapchooActionStyle: ButtonStyle {
  enum Emphasis: Equatable {
    case primary
    case secondary
    case quiet
    case destructive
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
    case .destructive: ChapchooTheme.danger
    case .quiet: palette?.ink ?? ChapchooTheme.accentText
    }
  }

  private var fill: Color {
    switch emphasis {
    case .primary: isEnabled ? palette?.swatch ?? ChapchooTheme.accent : ChapchooTheme.selected
    case .secondary: ChapchooTheme.surface
    case .destructive: ChapchooTheme.dangerSoft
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

struct ChapchooStack<Content: View>: View {
  enum Gap {
    case related, group, section

    var spacing: CGFloat {
      switch self {
      case .related: ChapchooMetrics.smallSpacing
      case .group: ChapchooMetrics.mediumSpacing
      case .section: ChapchooTheme.sheetInset
      }
    }
  }

  let gap: Gap
  @ViewBuilder let content: Content

  var body: some View {
    VStack(alignment: .leading, spacing: gap.spacing) { content }
  }
}

struct ChapchooRetryNotice: View {
  let message: String
  let retry: () -> Void

  var body: some View {
    ChapchooStack(gap: .related) {
      ChapchooNotice(message: message)
      Button("Try Again", systemImage: "arrow.clockwise", action: retry)
        .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
    }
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
      .chapchooCard(
        fill: ChapchooTheme.surfaceWarm, border: ChapchooTheme.borderStrong,
        radius: ChapchooMetrics.controlRadius
      )
      .background(KeyboardInputRegion())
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

struct ChapchooMessageActionStyle: ButtonStyle {
  var failure = false
  @Environment(\.isEnabled) private var isEnabled

  func makeBody(configuration: Configuration) -> some View {
    configuration.label
      .font(.footnote.weight(.medium))
      .foregroundStyle(failure ? ChapchooTheme.danger : ChapchooTheme.accentText)
      .padding(.horizontal, 11)
      .frame(minWidth: ChapchooMetrics.touchTarget, minHeight: 28)
      .background(failure ? ChapchooTheme.dangerSoft : ChapchooTheme.accentSoft, in: Capsule())
      .frame(minHeight: ChapchooMetrics.touchTarget)
      .contentShape(.rect)
      .opacity(!isEnabled ? 0.5 : configuration.isPressed ? 0.72 : 1)
  }
}
