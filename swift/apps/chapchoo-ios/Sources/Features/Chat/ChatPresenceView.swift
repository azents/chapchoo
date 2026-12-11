import SwiftUI

struct ChatPresenceView: View {
  let agent: ClientAgent
  let presentation: ChatActivityPresentation
  let compact: Bool
  let open: () -> Void
  let start: (() -> Void)?
  let canStart: Bool
  let enabled: Bool

  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @ScaledMetric(relativeTo: .subheadline) private var nameSize = 14.0
  @ScaledMetric(relativeTo: .caption) private var statusSize = 12.0

  private var palette: AgentColors { AgentColors(agent.palette) }
  private var shape: RoundedRectangle { .rect(cornerRadius: compact ? 20 : 28) }

  var body: some View {
    Group {
      if compact {
        VStack(spacing: -1) {
          portrait
          pill
        }
      } else {
        HStack(spacing: 4) {
          portrait
          pill
          if let start {
            Button("Start", action: start)
              .buttonStyle(ChapchooActionStyle(emphasis: .quiet, palette: palette))
              .disabled(!canStart)
          }
        }
      }
    }
    .frame(minHeight: 44)
  }

  private var portrait: some View {
    Button(action: open) {
      AgentMascot(assetKey: agent.mascot, size: compact ? 44 : 28)
        .padding(2)
        .background { surface(in: Circle()) }
        .contentShape(.circle)
    }
    .buttonStyle(.plain)
    .accessibilityLabel("Activity: \(agent.name)")
    .disabled(!enabled)
  }

  private var pill: some View {
    VStack(spacing: 0) {
      Button(action: open) {
        HStack(spacing: 4) {
          switch presentation {
          case .issue:
            ActivitySymbol(kind: .issue)
          case .status:
            ActivitySymbol(kind: .message)
          case .working:
            ActivitySymbol(kind: .working)
          case .idle, .refreshing:
            EmptyView()
          }
          Text(agent.name)
            .font(.system(size: nameSize, weight: .semibold))
            .foregroundStyle(palette.ink)
            .lineLimit(1)
            .frame(maxWidth: compact ? 90 : 192)
            .fixedSize(horizontal: true, vertical: false)
          if let text = presentation.label {
            Text(text)
              .font(.system(size: statusSize, weight: isIssue ? .semibold : .regular))
              .foregroundStyle(isIssue ? ChapchooTheme.danger : palette.ink)
              .lineLimit(compact ? 2 : 1)
              .frame(maxWidth: compact ? 190 : 240)
              .fixedSize(horizontal: true, vertical: true)
          }
          if case .refreshing = presentation {
            ProgressView()
              .controlSize(.mini)
              .tint(palette.ink)
              .accessibilityLabel("Updating Agent status")
          }
        }
        .foregroundStyle(isIssue ? ChapchooTheme.danger : palette.ink)
        .padding(.horizontal, compact ? 12 : 8)
        .frame(minHeight: compact ? 40 : 30)
        .contentShape(.rect)
      }
      .buttonStyle(.plain)
      .accessibilityIdentifier("chat-profile-status")
      .accessibilityHint("Opens work status")
      .disabled(!enabled)
      if compact, let start {
        Rectangle()
          .fill(palette.border)
          .frame(height: 1)
        Button("Start", action: start)
          .font(.system(size: statusSize, weight: .semibold))
          .foregroundStyle(palette.ink)
          .frame(maxWidth: .infinity, minHeight: 44)
          .buttonStyle(.plain)
          .disabled(!canStart)
      }
    }
    .fixedSize(horizontal: true, vertical: false)
    .background { surface(in: shape, issue: isIssue) }
    .modifier(ActivityPulse(active: presentation.isWorking, tint: palette.ink, shape: shape))
    .animation(reduceMotion ? nil : .easeInOut(duration: 0.24), value: presentation)
  }

  private var isIssue: Bool {
    if case .issue = presentation { return true }
    return false
  }

  private func surface<S: InsettableShape>(in shape: S, issue: Bool = false) -> some View {
    shape
      .fill(issue ? ChapchooTheme.overlay : palette.surface.opacity(0.34))
      .overlay {
        if issue { shape.fill(ChapchooTheme.danger.opacity(0.10)) }
      }
      .overlay {
        shape.strokeBorder(
          LinearGradient(
            colors: [ChapchooTheme.surface.opacity(0.65), .clear],
            startPoint: .top, endPoint: .bottom
          )
        )
      }
      .overlay { shape.strokeBorder(palette.border) }
      .shadow(color: palette.ink.opacity(0.04), radius: 8, y: 2)
      .allowsHitTesting(false)
  }
}

private struct ActivitySymbol: View {
  enum Kind {
    case message, working, issue
  }

  let kind: Kind

  var body: some View {
    Canvas { context, size in
      let scale = size.width / 24
      let point: (CGFloat, CGFloat) -> CGPoint = { CGPoint(x: $0 * scale, y: $1 * scale) }
      var path = Path()
      switch kind {
      case .message:
        path.move(to: point(20, 11))
        path.addCurve(to: point(12, 19), control1: point(20, 15.4), control2: point(16.4, 19))
        path.addLine(to: point(4, 19))
        path.addLine(to: point(5, 14))
        path.addCurve(to: point(20, 11), control1: point(1, 2), control2: point(20, -2))
      case .working:
        path.move(to: point(3, 12))
        for (horizontal, vertical) in [(7.0, 12.0), (10, 5), (14, 19), (17, 12), (21, 12)] {
          path.addLine(to: point(horizontal, vertical))
        }
      case .issue:
        path.addEllipse(
          in: CGRect(x: 3 * scale, y: 3 * scale, width: 18 * scale, height: 18 * scale))
        path.move(to: point(12, 8))
        path.addLine(to: point(12, 12))
        path.move(to: point(12, 16))
        path.addLine(to: point(12.01, 16))
      }
      context.stroke(
        path, with: .foreground,
        style: StrokeStyle(lineWidth: 1.6 * scale, lineCap: .round, lineJoin: .round))
    }
    .frame(width: 16, height: 16)
    .accessibilityHidden(true)
  }
}

private struct ActivityPulse: ViewModifier {
  private struct Frame {
    var horizontal: CGFloat = 1
    var vertical: CGFloat = 1
    var near = 0.0
    var far = 0.0
  }

  var active: Bool
  var tint: Color
  var shape: RoundedRectangle
  @Environment(\.accessibilityReduceMotion) private var reduceMotion

  func body(content: Content) -> some View {
    if active && !reduceMotion {
      content.keyframeAnimator(initialValue: Frame(), repeating: true) { view, frame in
        view
          .background {
            shape.fill(tint.opacity(frame.near)).blur(radius: 8)
            shape.fill(tint.opacity(frame.far)).blur(radius: 24)
          }
          .scaleEffect(x: frame.horizontal, y: frame.vertical)
      } keyframes: { _ in
        KeyframeTrack(\.horizontal) {
          CubicKeyframe(1.042, duration: 0.572)
          CubicKeyframe(1, duration: 1.144)
          CubicKeyframe(1.024, duration: 0.484)
          CubicKeyframe(1, duration: 1.056)
          LinearKeyframe(1, duration: 1.144)
        }
        KeyframeTrack(\.vertical) {
          CubicKeyframe(1.013, duration: 0.572)
          CubicKeyframe(1, duration: 1.144)
          CubicKeyframe(1.008, duration: 0.484)
          CubicKeyframe(1, duration: 1.056)
          LinearKeyframe(1, duration: 1.144)
        }
        KeyframeTrack(\.near) {
          CubicKeyframe(0.24, duration: 0.572)
          CubicKeyframe(0.07, duration: 0.484)
          CubicKeyframe(0, duration: 0.66)
          CubicKeyframe(0.15, duration: 0.484)
          CubicKeyframe(0.04, duration: 0.484)
          CubicKeyframe(0, duration: 0.572)
          LinearKeyframe(0, duration: 1.144)
        }
        KeyframeTrack(\.far) {
          CubicKeyframe(0.09, duration: 0.572)
          CubicKeyframe(0.16, duration: 0.484)
          CubicKeyframe(0, duration: 0.66)
          CubicKeyframe(0.05, duration: 0.484)
          CubicKeyframe(0.10, duration: 0.484)
          CubicKeyframe(0, duration: 0.572)
          LinearKeyframe(0, duration: 1.144)
        }
      }
    } else {
      content
    }
  }
}
