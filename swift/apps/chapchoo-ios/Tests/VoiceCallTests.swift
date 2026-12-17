import Foundation
import GRPCCore
import Testing

@testable import Chapchoo

@MainActor
private final class FixtureVoiceMedia: VoiceMedia {
  var failure: VoiceCallFailure?
  private(set) var muteChanges: [Bool] = []
  private(set) var closes = 0
  let closed = AsyncStream<Void>.makeStream()

  func connect(exchange: (String) async throws -> String) async throws {
    #expect(try await exchange("fixture-offer") == "fixture-answer")
  }

  func setMuted(_ value: Bool) {
    muteChanges.append(value)
  }

  func close() {
    closes += 1
    closed.continuation.yield()
  }
}

private func receive<Value: Sendable>(_ stream: AsyncStream<Value>) async -> Value? {
  var iterator = stream.makeAsyncIterator()
  return await iterator.next()
}

private func admittedCall() -> Chapchoo_Conversations_OwnerCallLeaseResult {
  var grant = Chapchoo_Conversations_ActiveCallLease()
  grant.callID = "fixture-call"
  grant.remainingMs = 60_000
  var result = Chapchoo_Conversations_OwnerCallLeaseResult()
  result.outcome = .admitted(grant)
  return result
}

private func retiredCall() -> Chapchoo_Conversations_OwnerCallLeaseResult {
  var result = Chapchoo_Conversations_OwnerCallLeaseResult()
  result.outcome = .retired(.init())
  return result
}

@MainActor
private final class SuspendedPermission {
  let presented = AsyncStream<Void>.makeStream()
  private var response: CheckedContinuation<Bool, Never>?

  func request() async -> Bool {
    await withCheckedContinuation { continuation in
      response = continuation
      presented.continuation.yield()
    }
  }

  func dismiss() {
    let pending = response
    response = nil
    pending?.resume(returning: true)
  }
}

private actor RetirementAttempts {
  private(set) var calls: [String] = []

  func record(_ callID: String) -> Bool {
    calls.append(callID)
    return calls.count == 1
  }
}

@MainActor
@Test(.timeLimit(.minutes(1)))
func cancelledVoiceAdmissionReleasesLateLeaseWithoutOpeningMicrophone() async {
  let started = AsyncStream<Void>.makeStream()
  let grant = AsyncStream<Chapchoo_Conversations_OwnerCallLeaseResult>.makeStream()
  let released = AsyncStream<String>.makeStream()
  let voice = ChatVoiceCall(
    permission: {
      Issue.record("A cancelled attempt asked for microphone access")
      return false
    })
  let transport = VoiceCallTransport(
    lease: { action in
      switch action {
      case .startAttemptID:
        started.continuation.yield()
        return await receive(grant.stream) ?? .init()
      case .endCallID(let callID):
        released.continuation.yield(callID)
        return retiredCall()
      case .renewCallID:
        Issue.record("A cancelled attempt renewed its lease")
        return .init()
      }
    },
    exchange: { _, _ in throw VoiceCallFailure.connection },
    isRetired: { _ in false })
  voice.start(using: transport, refresh: {})
  _ = await receive(started.stream)
  #expect(voice.phase == .connecting)
  voice.end()
  grant.continuation.yield(admittedCall())
  #expect(await receive(released.stream) == "fixture-call")
  #expect(voice.phase == .idle)
  #expect(voice.issue == nil)
}

@MainActor
@Test(.timeLimit(.minutes(1)))
func renewalFailureTearsDownVoiceAndReleasesItsExactLease() async {
  let reading = AsyncStream<Void>.makeStream()
  let captions = AsyncStream<Bool>.makeStream()
  let renew = AsyncStream<Void>.makeStream()
  let released = AsyncStream<String>.makeStream()
  let media = FixtureVoiceMedia()
  let voice = ChatVoiceCall(
    permission: { true }, openMedia: { media },
    waitForRenewal: { _ in _ = await receive(renew.stream) })
  let transport = VoiceCallTransport(
    lease: { action in
      switch action {
      case .startAttemptID: return admittedCall()
      case .renewCallID(let callID):
        #expect(callID == "fixture-call")
        throw VoiceCallFailure.connection
      case .endCallID(let callID):
        released.continuation.yield(callID)
        return retiredCall()
      }
    },
    exchange: { offer, callID in
      #expect(offer == "fixture-offer" && callID == "fixture-call")
      return "fixture-answer"
    },
    isRetired: { _ in
      reading.continuation.yield()
      return await receive(captions.stream) ?? false
    })
  voice.start(using: transport, refresh: {})
  _ = await receive(reading.stream)
  #expect(voice.phase == .listening)
  voice.toggleMute()
  #expect(voice.phase == .muted)
  #expect(media.muteChanges == [true])
  renew.continuation.yield()
  #expect(await receive(released.stream) == "fixture-call")
  #expect(voice.phase == .failed(.interrupted))
  #expect(media.closes == 1)
  #expect(voice.issue == .interrupted)
  voice.dismissIssue()
  #expect(voice.phase == .idle)
}

@Test
func voiceFailurePreservesAuthenticationAndConnectionStage() {
  let expired = RPCError(code: .unauthenticated, message: "Expired")
  #expect(VoiceCallFailure.classify(expired, connected: true) == .authentication)
  #expect(
    VoiceCallFailure.classify(ClientFailure.sessionExpired, connected: false) == .authentication)
  #expect(VoiceCallFailure.classify(ClientFailure.unavailable, connected: false) == .connection)
  #expect(VoiceCallFailure.classify(ClientFailure.unavailable, connected: true) == .interrupted)
}

@MainActor
@Test(
  .timeLimit(.minutes(1)),
  arguments: [
    VoiceCallFailure.microphone, .microphoneMissing, .microphoneUnavailable, .unsupported,
  ])
func voiceStartupFailureReleasesLeaseAndCanRetry(_ failure: VoiceCallFailure) async {
  let released = AsyncStream<String>.makeStream()
  let media = FixtureVoiceMedia()
  let voice = ChatVoiceCall(
    permission: { failure != .microphone },
    openMedia: {
      if failure == .unsupported { return media }
      #expect(failure != .microphone)
      throw failure
    })
  let transport = VoiceCallTransport(
    lease: { action in
      switch action {
      case .startAttemptID: return admittedCall()
      case .endCallID(let callID):
        released.continuation.yield(callID)
        return retiredCall()
      case .renewCallID:
        Issue.record("Unexpected renewal during startup failure")
        return .init()
      }
    },
    exchange: { _, _ in throw VoiceCallFailure.unsupported },
    isRetired: { _ in false })
  for _ in 0..<2 {
    voice.start(using: transport, refresh: {})
    #expect(voice.issue == nil)
    #expect(await receive(released.stream) == "fixture-call")
    #expect(voice.phase == .failed(failure))
  }
  voice.dismissIssue()
  #expect(voice.phase == .idle)
}

@MainActor
@Test(.timeLimit(.minutes(1)))
func retiredVoiceLeaseRestoresComposerAndClosesMediaWithoutError() async {
  let media = FixtureVoiceMedia()
  let voice = ChatVoiceCall(permission: { true }, openMedia: { media })
  voice.start(
    using: VoiceCallTransport(
      lease: { action in
        switch action {
        case .startAttemptID: return admittedCall()
        case .endCallID, .renewCallID:
          Issue.record("Already retired call received another control request")
          return .init()
        }
      },
      exchange: { _, _ in "fixture-answer" },
      isRetired: { _ in true }),
    refresh: { Issue.record("Retired call asked for another caption refresh") })
  _ = await receive(media.closed.stream)
  #expect(voice.phase == .idle)
  #expect(voice.started == nil)
  #expect(media.closes == 1)
  #expect(voice.issue == nil)
}

@MainActor
@Test(.timeLimit(.minutes(1)))
func endingDuringPermissionRetiresAndRetriesBeforeThePromptSettles() async {
  let permission = SuspendedPermission()
  defer { permission.dismiss() }
  let released = AsyncStream<String>.makeStream()
  let renewalGate = AsyncStream<Void>.makeStream()
  let attempts = RetirementAttempts()
  let voice = ChatVoiceCall(
    permission: { await permission.request() },
    openMedia: {
      Issue.record("An ended call opened media")
      throw VoiceCallFailure.connection
    },
    waitForRenewal: { _ in _ = await receive(renewalGate.stream) })
  voice.start(
    using: VoiceCallTransport(
      lease: { action in
        switch action {
        case .startAttemptID: return admittedCall()
        case .endCallID(let callID):
          if await attempts.record(callID) {
            throw RPCError(code: .unavailable, message: "Fixture retirement failure")
          }
          released.continuation.yield(callID)
          return retiredCall()
        case .renewCallID:
          Issue.record("An ended call renewed while permission was pending")
          return .init()
        }
      },
      exchange: { _, _ in throw VoiceCallFailure.connection },
      isRetired: { _ in false }),
    refresh: {})
  _ = await receive(permission.presented.stream)
  voice.end()
  #expect(await receive(released.stream) == "fixture-call")
  #expect(await attempts.calls == ["fixture-call", "fixture-call"])
  #expect(voice.phase == .idle)
  #expect(voice.issue == nil)
}
