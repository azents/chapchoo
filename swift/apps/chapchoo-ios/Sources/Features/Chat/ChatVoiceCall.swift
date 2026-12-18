import AVFAudio
import Foundation
import GRPCCore
import OSLog
import Observation

enum VoiceCallFailure: Error, Equatable {
  case busy, microphone, microphoneMissing, microphoneUnavailable, authentication
  case unsupported, connection, interrupted

  static func classify(_ error: any Error, connected: Bool) -> Self {
    if case ClientFailure.sessionExpired = error { return .authentication }
    if case ClientFailure.invalidCredentials = error { return .authentication }
    if let rpc = error as? RPCError, rpc.code == .unauthenticated { return .authentication }
    let failure = error as? VoiceCallFailure ?? .connection
    return connected && failure == .connection ? .interrupted : failure
  }
}

@MainActor
@Observable
final class ChatVoiceCall {
  enum Phase: Equatable {
    case idle, connecting, listening, muted
    case failed(VoiceCallFailure)
  }

  private(set) var phase = Phase.idle
  var issue: VoiceCallFailure? {
    if case .failed(let failure) = phase { return failure }
    return nil
  }
  private(set) var started: Date?
  private struct Lease {
    let id: String
    let conversationID: String?
    let transport: VoiceCallTransport
  }

  private static let logger = Logger(subsystem: "com.chapchoo.ios", category: "VoiceCall")
  private var attempt: UUID?
  @ObservationIgnored private var activeLease: Lease?
  @ObservationIgnored private var renewal: Task<Void, Never>?
  @ObservationIgnored private var expiry: Task<Void, Never>?
  @ObservationIgnored private var task: Task<Void, Never>?
  @ObservationIgnored private var pendingEnd: Task<Bool, Never>?
  @ObservationIgnored private var pendingEndLease: Lease?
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
    start(using: scope.transport(on: active), conversationID: conversationID, refresh: refresh)
  }

  func start(
    using transport: VoiceCallTransport, conversationID: String? = nil,
    refresh: @escaping @MainActor () async -> Void
  ) {
    guard attempt == nil else { return }
    let id = UUID()
    attempt = id
    phase = .connecting
    task = Task {
      await run(id, transport: transport, conversationID: conversationID, refresh: refresh)
    }
  }

  func end() {
    finish()
  }

  func dismissIssue() {
    if case .failed = phase { phase = .idle }
  }

  func interrupt() {
    if let attempt { fail(attempt, with: VoiceCallFailure.interrupted) }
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
    pendingEndLease = lease
    pendingEnd = Task {
      do {
        try await Self.release(lease)
        return true
      } catch  where Self.isTransient(error) {
        do {
          try await Self.release(lease)
          return true
        } catch {
          Self.reportRetirementFailure(error)
        }
      } catch {
        Self.reportRetirementFailure(error)
      }
      return false
    }
  }

  func waitForEnd(conversationID: String?) async -> Bool {
    guard let pendingEnd, let lease = pendingEndLease, lease.conversationID == conversationID else {
      return true
    }
    var ended = await pendingEnd.value
    if !ended {
      do {
        try await Self.release(lease)
        ended = true
      } catch {
        Self.reportRetirementFailure(error)
      }
    }
    if ended && pendingEndLease?.id == lease.id {
      self.pendingEnd = nil
      pendingEndLease = nil
    }
    return ended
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
    _ id: UUID, transport: VoiceCallTransport, conversationID: String?,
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
      let lease = Lease(id: grant.callID, conversationID: conversationID, transport: transport)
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
            fail(id, with: VoiceCallFailure.connection)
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
          if !Task.isCancelled { fail(id, with: error) }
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
        if let failure = peer.failure { throw failure }
        try await Task.sleep(for: .seconds(1))
      }
    } catch {
      if !Task.isCancelled { fail(id, with: error) }
    }
  }

  private func fail(_ id: UUID, with error: any Error) {
    guard attempt == id else { return }
    let failure = VoiceCallFailure.classify(error, connected: started != nil)
    finish()
    phase = .failed(failure)
  }
}
