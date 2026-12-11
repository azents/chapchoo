import Foundation

struct ChatActivityPresentation: Equatable {
  var label: String? = nil
  var refreshing = false
}

extension ChatSnapshot {
  /// Matches the hosted Chat indicator contract for both Computer kinds.
  var activityPresentation: ChatActivityPresentation {
    let computer = record.computer
    if computer.kind == .local && computer.connector != .connected {
      return .init(label: String(localized: "Mac is offline"))
    }
    if computer.phase != .completed {
      return .init(label: lifecycleActivityLabel(computer))
    }
    if computer.kind == .cloud && computer.power == .stopped {
      return .init(label: String(localized: "Stopped"))
    }
    if computer.connector != .connected || (computer.kind == .cloud && computer.power != .running) {
      return .init(refreshing: true)
    }
    if conversation.waitingForInput {
      return .init(label: String(localized: "Waiting for your answer"))
    }
    if conversation.hasObservedNative {
      let observed = conversation.observedNative
      switch observed.foreground {
      case .idle:
        return .init()
      case .requiresAction:
        return .init(label: String(localized: "Waiting for your answer"))
      case .running where observed.hasWorkID:
        let canWork = computer.kind == .local || computer.desired == .running
        return canWork ? nativeActivity(observed.progress) : .init()
      default:
        return .init(refreshing: true)
      }
    }
    if capture.status == .notStarted && !conversation.hasSavedAuthenticationID {
      return .init(label: String(localized: "Codex authentication required"))
    }
    if conversation.codexLaunchFailure != .unspecified {
      return .init(label: String(localized: "Codex failed to start"))
    }
    if case .failed = conversation.startup.observation {
      return .init()
    }
    if case .possibleForwarding = conversation.startup.observation {
      return .init(label: String(localized: "Codex running"), refreshing: true)
    }
    switch capture.status {
    case .loading:
      return .init(label: String(localized: "Codex running"), refreshing: true)
    case .notStarted:
      return .init(label: String(localized: "Send a message to start"))
    default:
      return .init(refreshing: true)
    }
  }

  private func nativeActivity(_ progress: Chapchoo_Conversations_ChatProgress)
    -> ChatActivityPresentation
  {
    switch progress.kind {
    case .thinking:
      return .init(label: String(localized: "Thinking"))
    case .computer:
      return .init(label: String(localized: "Using computer"))
    case .writing:
      return .init(label: String(localized: "Writing"))
    case .external:
      if progress.hasDisplayName && !progress.displayName.isEmpty {
        return .init(label: String(localized: "Using \(progress.displayName)"))
      }
      return .init(label: String(localized: "Using external tool"))
    case .otherBuiltin:
      return .init(label: String(localized: "Working"))
    default:
      return .init(refreshing: true)
    }
  }

  private func lifecycleActivityLabel(_ computer: Chapchoo_Computers_Computer) -> String? {
    if computer.phase == .blocked { return nil }
    if computer.action == .restart || (computer.desired == .running && computer.phase == .retiring)
    {
      return String(localized: "Restarting")
    }
    if computer.desired == .running && [.create, .start].contains(computer.action) {
      return String(localized: "Starting")
    }
    if computer.action == .stop { return String(localized: "Stopping") }
    switch computer.phase {
    case .accepted:
      return computer.action == .delete
        ? String(localized: "Deleting") : String(localized: "Preparing")
    case .retiring:
      return String(localized: "Stopping")
    case .starting:
      return String(localized: "Starting")
    case .deleting:
      return String(localized: "Deleting")
    case .uncertain where computer.desired == .stopped:
      return String(localized: "Verifying shutdown")
    default:
      return nil
    }
  }
}
