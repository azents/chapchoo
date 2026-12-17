import Foundation
import Testing

@testable import Chapchoo

@MainActor
private final class FixtureVoiceMedia: VoiceMedia {
  var interrupted = false
  private(set) var muteChanges: [Bool] = []
  private(set) var closes = 0

  func connect(exchange: (String) async throws -> String) async throws {
    #expect(try await exchange("fixture-offer") == "fixture-answer")
  }

  func setMuted(_ value: Bool) {
    muteChanges.append(value)
  }

  func close() {
    closes += 1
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
        return .init()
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
        return .init()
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
  #expect(voice.phase == .idle)
  #expect(media.closes == 1)
  #expect(voice.issue == VoiceCallFailure.connection.label)
}

@MainActor
@Test(.timeLimit(.minutes(1)))
func retiredVoiceLeaseRestoresComposerAndClosesMediaWithoutError() async {
  let released = AsyncStream<String>.makeStream()
  let media = FixtureVoiceMedia()
  let voice = ChatVoiceCall(permission: { true }, openMedia: { media })
  voice.start(
    using: VoiceCallTransport(
      lease: { action in
        switch action {
        case .startAttemptID: return admittedCall()
        case .endCallID(let callID):
          released.continuation.yield(callID)
          return .init()
        case .renewCallID:
          Issue.record("Already retired call received a renewal")
          return .init()
        }
      },
      exchange: { _, _ in "fixture-answer" },
      isRetired: { _ in true }),
    refresh: { Issue.record("Retired call asked for another caption refresh") })
  #expect(await receive(released.stream) == "fixture-call")
  #expect(voice.phase == .idle)
  #expect(voice.started == nil)
  #expect(media.closes == 1)
  #expect(voice.issue == nil)
}
