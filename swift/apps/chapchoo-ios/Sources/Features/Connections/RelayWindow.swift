import Foundation
import GRPCCore

/// Only encrypted records live here. The inner socket and its reader survive
/// a change of RPC. Ordered ACKs apply to one stream, offsets across streams.
actor RelayWindow {
  static let header = "x-chapchoo-segment-bin"
  static let limit = 8

  enum Record: Sendable {
    case legacy
    case frame(Data)
  }

  private var key: [UInt8]?
  private var confirmed: UInt64 = 0
  private var received: UInt64 = 0
  private var generation: UInt64 = 0
  private var pending: [Data] = []
  private var output: AsyncStream<Record>.Continuation?
  private let credits = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingOldest(limit))

  private(set) var recoveryDeadline: ContinuousClock.Instant?
  var negotiated: Bool { key != nil }

  func request(route: String, initial: Metadata) throws -> Metadata {
    output = nil
    guard let key else {
      var metadata = initial
      metadata.addBinary([1], forKey: Self.header)
      return metadata
    }
    guard generation < UInt64.max else { throw ClientFailure.invalidResponse }
    recoveryDeadline = recoveryDeadline ?? .now.advanced(by: .seconds(10))
    generation += 1
    var metadata: Metadata = ["x-chapchoo-route": .string(route)]
    var bytes = key
    withUnsafeBytes(of: received.bigEndian) { bytes.append(contentsOf: $0) }
    withUnsafeBytes(of: generation.bigEndian) { bytes.append(contentsOf: $0) }
    metadata.addBinary(bytes, forKey: Self.header)
    return metadata
  }

  func attach(_ metadata: Metadata, to stream: AsyncStream<Record>.Continuation) throws -> Bool {
    let values = Array(metadata[binaryValues: Self.header])
    if values.isEmpty && key == nil {
      stream.yield(.legacy)
      return false
    }
    guard values.count == 1, let value = values.first, value.count == 40 else {
      throw ClientFailure.invalidResponse
    }
    let token = Array(value.prefix(32))
    let count = value.suffix(8).reduce(UInt64.zero) { ($0 << 8) | UInt64($1) }
    guard key == nil || token == key, count >= confirmed,
      count - confirmed <= UInt64(pending.count)
    else { throw ClientFailure.invalidResponse }
    if key == nil {
      key = token
      for _ in 0..<Self.limit { credits.continuation.yield(()) }
    }
    while confirmed < count { try acknowledge() }
    recoveryDeadline = nil
    output = stream
    for data in pending { stream.yield(.frame(data)) }
    return true
  }

  func read(_ receive: @Sendable () async throws -> Data) async throws {
    for await _ in credits.stream {
      try Task.checkCancellation()
      let data = try await receive()
      guard !data.isEmpty, data.count <= 16_384, pending.count < Self.limit else {
        throw ClientFailure.invalidResponse
      }
      pending.append(data)
      output?.yield(.frame(data))
    }
  }

  func acknowledge() throws {
    guard !pending.isEmpty, confirmed < UInt64.max else { throw ClientFailure.invalidResponse }
    pending.removeFirst()
    confirmed += 1
    credits.continuation.yield(())
  }

  func delivered() throws {
    guard received < UInt64.max else { throw ClientFailure.invalidResponse }
    received += 1
    output?.yield(.frame(Data()))
  }
}
