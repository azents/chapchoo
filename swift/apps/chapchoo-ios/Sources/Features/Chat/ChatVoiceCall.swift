import AVFAudio
import Foundation
import GRPCCore
import Observation

enum VoiceCallFailure: Error {
  case busy, microphone, unsupported, connection

  var label: String {
    switch self {
    case .busy: String(localized: "Voice conversation is active on another device.")
    case .microphone: String(localized: "Allow microphone access in Settings to start voice.")
    case .unsupported: String(localized: "This connection doesn’t support voice conversations.")
    case .connection: String(localized: "Could not connect voice. Try again.")
    }
  }
}

@MainActor
@Observable
final class ChatVoiceCall {
  enum Phase {
    case idle, connecting, listening, muted
  }

  private(set) var phase = Phase.idle
  private(set) var issue: String?
  private(set) var started: Date?
  private var attempt: UUID?
  @ObservationIgnored private var task: Task<Void, Never>?
  @ObservationIgnored private var media: (any VoiceMedia)?
  private let tabID = UUID().uuidString

  private let permission: @MainActor () async -> Bool
  private let openMedia: @MainActor () throws -> any VoiceMedia
  private let waitForRenewal: @Sendable (Duration) async throws -> Void

  init(
    permission: @escaping @MainActor () async -> Bool = {
      await AVAudioApplication.requestRecordPermission()
    },
    openMedia: @escaping @MainActor () throws -> any VoiceMedia = { try VoiceCallMedia() },
    waitForRenewal: @escaping @Sendable (Duration) async throws -> Void = {
      try await Task.sleep(for: $0)
    }
  ) {
    self.permission = permission
    self.openMedia = openMedia
    self.waitForRenewal = waitForRenewal
  }

  func start(
    on active: ActiveClient, agentID: String, conversationID: String,
    refresh: @escaping @MainActor () async -> Void
  ) {
    let scope = VoiceCallScope(agentID: agentID, conversationID: conversationID, tabID: tabID)
    start(using: scope.transport(on: active), refresh: refresh)
  }

  func start(using transport: VoiceCallTransport, refresh: @escaping @MainActor () async -> Void) {
    guard attempt == nil else { return }
    let id = UUID()
    attempt = id
    issue = nil
    phase = .connecting
    task = Task { await run(id, transport: transport, refresh: refresh) }
  }

  func end() {
    attempt = nil
    task?.cancel()
    task = nil
    media?.close()
    media = nil
    started = nil
    phase = .idle
  }

  func toggleMute() {
    guard let media, phase == .listening || phase == .muted else { return }
    let mute = phase == .listening
    media.setMuted(mute)
    phase = mute ? .muted : .listening
  }

  private func run(
    _ id: UUID, transport: VoiceCallTransport,
    refresh: @escaping @MainActor () async -> Void
  ) async {
    var lease: String?
    var renewal: Task<Void, Never>?
    var expiry: Task<Void, Never>?
    defer {
      renewal?.cancel()
      expiry?.cancel()
      if attempt == id { end() }
      if let lease {
        Task { _ = try? await transport.lease(.endCallID(lease)) }
      }
    }

    do {
      let requested = ContinuousClock.now
      // Let admission settle after local cancellation so a late grant can be retired.
      let admission = Task { try await transport.lease(.startAttemptID(id.uuidString)) }
      let result = try await admission.value
      if case .admitted(let grant) = result.outcome {
        lease = grant.callID
      }
      try Task.checkCancellation()
      guard case .admitted(let grant) = result.outcome else {
        if case .busy = result.outcome { throw VoiceCallFailure.busy }
        throw VoiceCallFailure.connection
      }
      var deadline = requested.advanced(by: .milliseconds(grant.remainingMs))
      guard ContinuousClock.now < deadline else { throw VoiceCallFailure.connection }
      expiry = Task {
        while !Task.isCancelled {
          let current = deadline
          do { try await Task.sleep(until: current, clock: .continuous) } catch { return }
          if deadline == current {
            fail(id, with: .connection)
            return
          }
        }
      }
      renewal = Task {
        do {
          while !Task.isCancelled {
            let remaining = ContinuousClock.now.duration(to: deadline)
            guard remaining > .zero else { throw VoiceCallFailure.connection }
            try await waitForRenewal(remaining / 2)
            let requested = ContinuousClock.now
            let result = try await transport.lease(.renewCallID(grant.callID))
            guard !Task.isCancelled, attempt == id else { return }
            if case .retired = result.outcome {
              end()
              return
            }
            guard case .current(let next) = result.outcome, next.callID == grant.callID,
              ContinuousClock.now < deadline
            else { throw VoiceCallFailure.connection }
            deadline = requested.advanced(by: .milliseconds(next.remainingMs))
          }
        } catch {
          if !Task.isCancelled { fail(id, with: .connection) }
        }
      }

      let allowed = await permission()
      try Task.checkCancellation()
      guard allowed else { throw VoiceCallFailure.microphone }
      let peer = try openMedia()
      media = peer
      try await peer.connect { try await transport.exchange($0, grant.callID) }
      try Task.checkCancellation()
      started = Date()
      phase = .listening

      while !Task.isCancelled {
        do {
          let retired = try await transport.isRetired(grant.callID)
          try Task.checkCancellation()
          if retired { return }
          await refresh()
        } catch let error as RPCError
          where [.unavailable, .resourceExhausted, .deadlineExceeded].contains(error.code)
        {
          // Captions resume from the current retained window on a transient miss.
        }
        if peer.interrupted { throw VoiceCallFailure.connection }
        try await Task.sleep(for: .seconds(1))
      }
    } catch {
      if !Task.isCancelled { fail(id, with: error as? VoiceCallFailure ?? .connection) }
    }
  }

  private func fail(_ id: UUID, with failure: VoiceCallFailure) {
    guard attempt == id else { return }
    issue = failure.label
    end()
  }
}
