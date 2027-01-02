import CryptoKit
import Foundation
import GRPCCore
import Network

extension Data {
  var relayText: String {
    base64EncodedString().replacingOccurrences(of: "+", with: "-")
      .replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
  }

  static func relayHash(_ values: Data...) -> Data {
    var digest = SHA256()
    for value in values { digest.update(data: value) }
    return Data(digest.finalize())
  }
}

extension NWConnection {
  func receiveRelay() async throws -> Data {
    try await withCheckedThrowingContinuation { result in
      receive(minimumIncompleteLength: 1, maximumLength: 16_384) { data, _, _, _ in
        if let data, !data.isEmpty {
          result.resume(returning: data)
        } else {
          result.resume(throwing: ClientFailure.unavailable)
        }
      }
    }
  }

  func sendRelay(_ data: Data) async throws {
    try await withCheckedThrowingContinuation { (result: CheckedContinuation<Void, any Error>) in
      send(
        content: data,
        completion: .contentProcessed { error in
          if let error { result.resume(throwing: error) } else { result.resume() }
        })
    }
  }
}

enum RelayCarrier {
  // A Mac can still be publishing its lane. Retry only this read within
  // RelayPipe's setup deadline, including when one lookup times out.
  static func locate(_ request: () async throws -> Chapchoo_Relay_Ticket) async throws
    -> Chapchoo_Relay_Ticket
  {
    var delay = 100
    while true {
      try Task.checkCancellation()
      do {
        return try await request()
      } catch let error as RPCError
        where error.code == .unavailable || error.code == .deadlineExceeded
      {
        try await Task.sleep(for: .milliseconds(delay))
        delay = min(2_000, delay * 2)
      }
    }
  }

  static func forward(peer: NWConnection, origin: ServerAddress, installation: Data, lane: Data)
    async throws
  {
    let transport = try await ServerTransport.connect(to: origin, resolver: LocalPeerResolver())
    let rpc = GRPCClient(transport: transport)
    let pump = Task { try await rpc.runConnections() }
    defer {
      peer.cancel()
      pump.cancel()
    }
    var route = Chapchoo_Relay_Route()
    route.id = Data.relayHash(Data("chapchoo.relay.route.v1\0".utf8), installation, lane)
    var metadata: Metadata = ["x-chapchoo-route": .string(route.id.relayText)]
    let placement = Chapchoo_Relay_Placement.Client(wrapping: rpc)
    let ticket = try await locate {
      try await placement.locate(route, metadata: metadata, options: VerifiedConnection.deadline)
    }
    guard ticket.binding.count == 32 else { throw ClientFailure.invalidResponse }
    var admission = Chapchoo_Relay_Admission()
    admission.binding = ticket.binding
    metadata.addBinary(Array(try admission.serializedData()), forKey: "x-chapchoo-open-bin")
    let window = RelayWindow()
    let client = Chapchoo_Relay_Relay.Client(wrapping: rpc)
    try await withThrowingTaskGroup(of: Void.self) { group in
      defer {
        peer.cancel()
        group.cancelAll()
      }
      group.addTask { try await window.read { try await peer.receiveRelay() } }
      group.addTask { [metadata, route] in
        var delay = 100
        while !Task.isCancelled {
          let headers = try await window.request(route: route.id.relayText, initial: metadata)
          do {
            try await withThrowingTaskGroup(of: Bool.self) { calls in
              defer { calls.cancelAll() }
              calls.addTask {
                try await segment(client, headers, window, peer)
                return true
              }
              if let deadline = await window.recoveryDeadline {
                calls.addTask {
                  try await Task.sleep(until: deadline, clock: .continuous)
                  if await window.recoveryDeadline != nil { throw ClientFailure.unavailable }
                  return false
                }
              }
              while let finished = try await calls.next() {
                if finished { return }
              }
            }
            guard await window.negotiated else { return }
            delay = 100
          } catch let error as RPCError {
            try Task.checkCancellation()
            guard await window.negotiated,
              [.unavailable, .internalError, .unknown, .cancelled, .deadlineExceeded].contains(
                error.code)
            else { throw error }
            if let deadline = await window.recoveryDeadline, ContinuousClock.now >= deadline {
              throw error
            }
            try await Task.sleep(for: .milliseconds(delay))
            delay = min(1000, delay * 2)
          }
        }
      }
      _ = try await group.next()
    }
  }

  private static func segment(
    _ client: Chapchoo_Relay_Relay.Client<ServerTransport>,
    _ headers: Metadata, _ window: RelayWindow, _ peer: NWConnection
  ) async throws {
    let records = AsyncStream<RelayWindow.Record>.makeStream(
      bufferingPolicy: .bufferingOldest(2 * RelayWindow.limit))
    defer { records.continuation.finish() }
    var options = CallOptions.defaults
    options.maxResponseMessageBytes = 16_388
    try await client.open(
      metadata: headers, options: options,
      requestProducer: { writer in
        for await record in records.stream {
          try Task.checkCancellation()
          switch record {
          case .legacy:
            while !Task.isCancelled {
              var chunk = Chapchoo_Relay_Chunk()
              chunk.data = try await peer.receiveRelay()
              try await writer.write(chunk)
            }
          case .frame(let data):
            var chunk = Chapchoo_Relay_Chunk()
            chunk.data = data
            try await writer.write(chunk)
          }
        }
      },
      onResponse: { response in
        defer { records.continuation.finish() }
        let accepted = try response.accepted.get()
        let segmented = try await window.attach(accepted.metadata, to: records.continuation)
        defer { if !segmented { peer.cancel() } }
        for try await frame in response.messages {
          if segmented && frame.data.isEmpty {
            try await window.acknowledge()
          } else {
            guard (1...16_384).contains(frame.data.count) else {
              throw ClientFailure.invalidResponse
            }
            try await peer.sendRelay(frame.data)
            if segmented { try await window.delivered() }
          }
        }
      })
  }
}
