import AVFAudio
import Foundation
import GRPCCore
import OSLog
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
  private struct Lease {
    let id: String
    let transport: VoiceCallTransport
  }

  private static let logger = Logger(subsystem: "com.chapchoo.ios", category: "VoiceCall")
  private var attempt: UUID?
  @ObservationIgnored private var activeLease: Lease?
  @ObservationIgnored private var renewal: Task<Void, Never>?
  @ObservationIgnored private var expiry: Task<Void, Never>?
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
    finish()
  }

  private func finish(remoteAlreadyRetired: Bool = false) {
    let lease = activeLease
    activeLease = nil
    attempt = nil
    renewal?.cancel()
    renewal = nil
    expiry?.cancel()
    expiry = nil
    task?.cancel()
    task = nil
    media?.close()
    media = nil
    started = nil
    phase = .idle
    if let lease, !remoteAlreadyRetired { retire(lease) }
  }

  private func retire(_ lease: Lease) {
    Task {
      do {
        try await Self.release(lease)
      } catch  where Self.isTransient(error) {
        do {
          try await Self.release(lease)
        } catch {
          Self.reportRetirementFailure(error)
        }
      } catch {
        Self.reportRetirementFailure(error)
      }
    }
  }

  private static func release(_ lease: Lease) async throws {
    let result = try await lease.transport.lease(.endCallID(lease.id))
    guard case .retired = result.outcome else { throw VoiceCallFailure.connection }
  }

  private static func isTransient(_ error: any Error) -> Bool {
    if case ClientFailure.unavailable = error { return true }
    guard let error = error as? RPCError else { return false }
    return [.unavailable, .resourceExhausted, .deadlineExceeded].contains(error.code)
  }

  private static func reportRetirementFailure(_ error: any Error) {
    let reason =
      (error as? RPCError).map { String(describing: $0.code) }
      ?? String(describing: type(of: error))
    logger.error("Voice lease retirement could not be confirmed: \(reason, privacy: .public)")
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
    defer { if attempt == id { finish() } }

    do {
      let requested = ContinuousClock.now
      // Let admission settle after local cancellation so a late grant can be retired.
      let admission = Task { try await transport.lease(.startAttemptID(id.uuidString)) }
      let result = try await admission.value
      guard case .admitted(let grant) = result.outcome else {
        try Task.checkCancellation()
        if case .busy = result.outcome { throw VoiceCallFailure.busy }
        throw VoiceCallFailure.connection
      }
      let lease = Lease(id: grant.callID, transport: transport)
      guard !Task.isCancelled, attempt == id else {
        retire(lease)
        return
      }
      activeLease = lease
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
            guard !Task.isCancelled, attempt == id else { return }
            let requested = ContinuousClock.now
            let result = try await transport.lease(.renewCallID(grant.callID))
            guard !Task.isCancelled, attempt == id else { return }
            if case .retired = result.outcome {
              finish(remoteAlreadyRetired: true)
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
          if retired {
            finish(remoteAlreadyRetired: true)
            return
          }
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
