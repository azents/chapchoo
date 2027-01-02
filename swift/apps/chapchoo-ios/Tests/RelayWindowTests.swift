import Foundation
import GRPCCore
import Testing

@testable import Chapchoo

private func segmentMetadata(_ count: UInt8, token: UInt8 = 9) -> Metadata {
  var metadata = Metadata()
  let prefix = Array(repeating: token, count: 32)
  metadata.addBinary(prefix + Array(repeating: 0, count: 7) + [count], forKey: RelayWindow.header)
  return metadata
}

@Test
func handoffKeepsOnlyUnconfirmedRecords() async throws {
  let window = RelayWindow()
  let first = AsyncStream<RelayWindow.Record>.makeStream()
  let initial: Metadata = ["x-chapchoo-open-bin": .binary([7])]
  _ = try await window.request(route: "fixture", initial: initial)
  let attached = try await window.attach(segmentMetadata(0), to: first.continuation)
  #expect(attached)
  let producer = Task { try await window.read { Data([42]) } }
  defer { producer.cancel() }
  var frames = first.stream.makeAsyncIterator()
  for _ in 0..<RelayWindow.limit {
    guard case .frame(let data) = await frames.next() else {
      Issue.record("Missing encrypted record")
      return
    }
    #expect(data == Data([42]))
  }
  producer.cancel()
  _ = try await producer.value
  try await window.delivered()
  let request = try await window.request(route: "fixture", initial: initial)
  #expect(Array(request[binaryValues: "x-chapchoo-open-bin"]).isEmpty)
  let bytes = try #require(Array(request[binaryValues: RelayWindow.header]).first)
  #expect(bytes.count == 48)
  #expect(bytes[39] == 1)
  #expect(bytes[47] == 1)
  let next = AsyncStream<RelayWindow.Record>.makeStream()
  _ = try await window.attach(segmentMetadata(7), to: next.continuation)
  next.continuation.finish()
  var records = 0
  for await _ in next.stream { records += 1 }
  #expect(records == 1)
  try await window.acknowledge()
  await #expect(throws: ClientFailure.self) { try await window.acknowledge() }
}

@Test
func handoffRejectsChangedKeyOrImpossibleOffset() async throws {
  let window = RelayWindow()
  let stream = AsyncStream<RelayWindow.Record>.makeStream()
  _ = try await window.attach(segmentMetadata(0), to: stream.continuation)
  for invalid in [Metadata(), segmentMetadata(0, token: 5), segmentMetadata(1)] {
    await #expect(throws: ClientFailure.self) {
      try await window.attach(invalid, to: stream.continuation)
    }
  }
}

@Test func relayLookupRecoversFromADeadlineAndStopsOnDenial() async throws {
  var calls = 0
  let ticket = try await RelayCarrier.locate {
    calls += 1
    if calls == 1 { throw RPCError(code: .deadlineExceeded, message: "Lookup timeout") }
    var result = Chapchoo_Relay_Ticket()
    result.binding = Data(repeating: 7, count: 32)
    return result
  }
  #expect(calls == 2)
  #expect(ticket.binding.count == 32)
  do {
    _ = try await RelayCarrier.locate {
      calls += 1
      if calls > 3 { return ticket }
      throw RPCError(code: .permissionDenied, message: "Denied")
    }
    Issue.record("A rejected relay lookup was retried.")
  } catch let error as RPCError {
    #expect(error.code == .permissionDenied)
  }
  #expect(calls == 3)
}
