import SwiftUI

extension VoiceCallFailure {
  var message: (title: String, help: String) {
    switch self {
    case .busy:
      (
        String(localized: "Another device is in this call"),
        String(localized: "End the call there, then try again.")
      )
    case .microphone:
      (
        String(localized: "Microphone access is blocked"),
        String(localized: "Allow microphone access in Settings.")
      )
    case .microphoneMissing:
      (
        String(localized: "No microphone found"),
        String(localized: "Connect a microphone or headset.")
      )
    case .microphoneUnavailable:
      (
        String(localized: "Couldn’t start the microphone"),
        String(localized: "Check your audio input settings.")
      )
    case .authentication:
      (String(localized: "Sign-in required"), String(localized: "Sign in again to start a call."))
    case .unsupported:
      (
        String(localized: "This connection doesn’t support calls"),
        String(localized: "You can still send a message.")
      )
    case .connection:
      (
        String(localized: "The call could not connect"),
        String(localized: "Check your network connection and try again.")
      )
    case .interrupted:
      (
        String(localized: "The call was disconnected"),
        String(localized: "Check your network connection.")
      )
    }
  }

  fileprivate var symbol: String {
    switch self {
    case .microphone, .microphoneMissing, .microphoneUnavailable: "mic.slash"
    case .connection, .interrupted: "wifi.slash"
    case .unsupported, .authentication, .busy: "exclamationmark.circle"
    }
  }
}

struct VoiceFeedback: View {
  let issue: VoiceCallFailure
  let canStart: Bool
  let retry: () -> Void
  let dismiss: () -> Void
  @Environment(\.dynamicTypeSize) private var typeSize

  var body: some View {
    GeometryReader { geometry in
      let compact = geometry.size.width <= 600 || typeSize.isAccessibilitySize
      ViewThatFits(in: .vertical) {
        card(compact: compact).fixedSize(horizontal: false, vertical: true)
        ScrollView { card(compact: compact) }
      }
      .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
    }
    .accessibilityAction(.escape, dismiss)
    .onAppear {
      AccessibilityNotification.Announcement("\(issue.message.title). \(issue.message.help)").post()
    }
  }

  private func card(compact: Bool) -> some View {
    HStack(alignment: compact ? .top : .center, spacing: ChapchooMetrics.smallSpacing) {
      Image(systemName: issue.symbol)
        .font(.system(size: 17))
        .foregroundStyle(ChapchooTheme.warning)
        .frame(width: 34, height: 34)
        .background(ChapchooTheme.warningSoft, in: Circle())
        .accessibilityHidden(true)

      VStack(alignment: .leading, spacing: 1) {
        Text(issue.message.title).font(.subheadline.weight(.semibold))
        Text(issue.message.help).font(.footnote).foregroundStyle(ChapchooTheme.quiet)
      }
      .frame(maxWidth: compact ? .infinity : nil, alignment: .leading)
      .accessibilityElement(children: .combine)

      if !compact && canStart && issue != .authentication && issue != .unsupported {
        Button("Try again", action: retry)
          .accessibilityIdentifier("voice-retry")
          .font(.footnote.weight(.medium))
          .padding(.horizontal, ChapchooMetrics.mediumSpacing)
          .frame(height: 34)
          .background(ChapchooTheme.navigation, in: .rect(cornerRadius: 9))
          .frame(minHeight: ChapchooMetrics.touchTarget)
          .fixedSize()
      }
      Button(action: dismiss) {
        Image(systemName: "xmark")
          .foregroundStyle(ChapchooTheme.quiet)
          .frame(width: ChapchooMetrics.touchTarget, height: ChapchooMetrics.touchTarget)
          .contentShape(Rectangle())
      }
      .accessibilityLabel("Dismiss voice feedback")
      .accessibilityIdentifier("voice-feedback-close")
      .keyboardShortcut(.cancelAction)
      .padding(.top, compact ? -5 : 0)
      .padding(.trailing, -5)
    }
    .buttonStyle(.plain)
    .foregroundStyle(ChapchooTheme.ink)
    .padding(10)
    .chapchooCard(radius: ChapchooMetrics.controlRadius)
    .shadow(color: .black.opacity(0.07), radius: 8, y: 4)
  }
}
