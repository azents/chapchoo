import Foundation

enum ChatActivityPresentation: Equatable {
  case idle
  case refreshing(String? = nil)
  case status(String)
  case working(String)
  case issue(String)

  var label: String? {
    switch self {
    case .idle: nil
    case .refreshing(let label): label
    case .status(let label), .working(let label), .issue(let label): label
    }
  }

  var isWorking: Bool {
    if case .working = self { return true }
    return false
  }
}

extension ChatSnapshot {
  /// Matches the hosted Chat indicator contract for both Computer kinds.
  var activityPresentation: ChatActivityPresentation {
    let computer = record.computer
    if computer.kind == .local && computer.connector != .connected {
      return .status(String(localized: "Mac is offline"))
    }
    if computer.phase != .completed {
      return lifecycleActivityLabel(computer).map(ChatActivityPresentation.status) ?? .idle
    }
    if computer.kind == .cloud && computer.power == .stopped {
      return .status(String(localized: "Stopped"))
    }
    if computer.connector != .connected || (computer.kind == .cloud && computer.power != .running) {
      return .refreshing()
    }
    if conversation.waitingForInput {
      return .status(String(localized: "Waiting for your answer"))
    }
    if conversation.hasObservedNative {
      let observed = conversation.observedNative
      switch observed.foreground {
      case .idle:
        return .idle
      case .requiresAction:
        return .status(String(localized: "Waiting for your answer"))
      case .running where observed.hasWorkID:
        let canWork = computer.kind == .local || computer.desired == .running
        return canWork ? nativeActivity(observed.progress) : .idle
      default:
        return .refreshing()
      }
    }
    if capture.status == .notStarted && !conversation.hasSavedAuthenticationID {
      return .issue(String(localized: "Codex authentication required"))
    }
    if conversation.codexLaunchFailure != .unspecified {
      return .issue(String(localized: "Codex failed to start"))
    }
    if case .failed = conversation.startup.observation {
      return .idle
    }
    if case .possibleForwarding = conversation.startup.observation {
      return .refreshing(String(localized: "Codex running"))
    }
    switch capture.status {
    case .loading:
      return .refreshing(String(localized: "Codex running"))
    case .notStarted:
      return .status(String(localized: "Send a message to start"))
    default:
      return .refreshing()
    }
  }

  private func nativeActivity(_ progress: Chapchoo_Conversations_ChatProgress)
    -> ChatActivityPresentation
  {
    switch progress.kind {
    case .thinking:
      return .working(String(localized: "Thinking"))
    case .computer:
      return .working(String(localized: "Using computer"))
    case .writing:
      return .working(String(localized: "Writing"))
    case .gitHub:
      return .working(String(localized: "Using GitHub"))
    case .external:
      if progress.hasDisplayName && !progress.displayName.isEmpty {
        return .working(String(localized: "Using \(progress.displayName)"))
      }
      return .working(String(localized: "Using external tool"))
    case .otherBuiltin:
      return .working(String(localized: "Working"))
    default:
      return .refreshing()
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

/// Only scheduled retries consume the quiet period. Stream events can arrive in bursts.
struct WorkStatusRecovery {
  private var retriesLeft = 3

  mutating func failed(retry: Bool) {
    if retry && retriesLeft > 0 { retriesLeft -= 1 }
  }

  var presentation: ChatActivityPresentation {
    retriesLeft == 0
      ? .status(String(localized: "Could not refresh work status.")) : .refreshing()
  }
}
