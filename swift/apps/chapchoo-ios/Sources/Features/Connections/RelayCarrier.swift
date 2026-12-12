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
    let ticket: Chapchoo_Relay_Ticket = try await Chapchoo_Relay_Placement.Client(wrapping: rpc)
      .locate(route, metadata: metadata, options: VerifiedConnection.deadline)
    guard ticket.binding.count == 32 else { throw ClientFailure.invalidResponse }
    var admission = Chapchoo_Relay_Admission()
    admission.binding = ticket.binding
    metadata.addBinary(Array(try admission.serializedData()), forKey: "x-chapchoo-open-bin")
    var options = CallOptions.defaults
    options.maxResponseMessageBytes = 16_388
    try await Chapchoo_Relay_Relay.Client(wrapping: rpc).open(
      metadata: metadata, options: options,
      requestProducer: { writer in
        defer { peer.cancel() }
        while !Task.isCancelled {
          var chunk = Chapchoo_Relay_Chunk()
          chunk.data = try await peer.receiveRelay()
          try await writer.write(chunk)
        }
      },
      onResponse: { response in
        defer { peer.cancel() }
        for try await frame in response.messages {
          guard (1...16_384).contains(frame.data.count) else { throw ClientFailure.invalidResponse }
          try await peer.sendRelay(frame.data)
        }
      })
  }
}
