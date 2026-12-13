import CryptoKit
import Darwin
import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2TransportServices
import NIOCore
import NIOPosix
import Network
import Synchronization

// The only bytes on the ephemeral loopback hop are pinned TLS records.
// The unencrypted HTTP/2 codec connects over a private socket pair.
final class RelayPipe: Sendable {
  let admission = LocalSocketAdmission()
  private let inner: NWConnection
  private let peer: NWConnection
  private let socket: Int32
  private let tasks = Mutex<[Task<Void, Never>]>([])
  private let input = DispatchQueue(label: "com.chapchoo.relay.input")
  private let output = DispatchQueue(label: "com.chapchoo.relay.output")

  private init(inner: NWConnection, peer: NWConnection, socket: Int32) {
    self.inner = inner
    self.peer = peer
    self.socket = socket
  }

  deinit {
    inner.cancel()
    peer.cancel()
    Darwin.close(socket)
  }

  func close() {
    admission.close()
    inner.cancel()
    peer.cancel()
    Darwin.shutdown(socket, SHUT_RDWR)
    let running = tasks.withLock { value in
      defer { value.removeAll() }
      return value
    }
    for task in running { task.cancel() }
  }

  private func run(_ operation: @Sendable @escaping () async throws -> Void) {
    let task = Task { [weak self] in
      defer { self?.close() }
      do { try await operation() } catch { return }
    }
    tasks.withLock { value in
      if admission.open { value.append(task) } else { task.cancel() }
    }
  }

  private enum Event: Sendable {
    case listening(NWEndpoint.Port)
    case connected(NWConnection)
    case secure
  }

  static func open(origin: ServerAddress, installation: Data, lane: Data) async throws
    -> (ServerTransport, RelayPipe, RelayBinding)
  {
    guard !origin.isLocalHTTP, installation.count == 65, lane.count == 32 else {
      throw ClientFailure.invalidAddress
    }
    let queue = DispatchQueue(label: "com.chapchoo.relay.transport")
    let parameters = NWParameters.tcp
    parameters.requiredLocalEndpoint = .hostPort(host: .ipv4(.loopback), port: .any)
    let listener = try NWListener(using: parameters)
    let (events, result) = AsyncThrowingStream<Event, any Error>.makeStream()
    let timeout = Task {
      try await Task.sleep(for: .seconds(20))
      result.finish(throwing: ClientFailure.unavailable)
    }
    defer {
      timeout.cancel()
      listener.cancel()
      result.finish()
    }
    listener.stateUpdateHandler = { [weak listener] state in
      if case .ready = state, let port = listener?.port { result.yield(.listening(port)) }
      if case .failed(let error) = state { result.finish(throwing: error) }
    }
    listener.newConnectionHandler = { connection in
      if case .terminated = result.yield(.connected(connection)) { connection.cancel() }
    }
    listener.start(queue: queue)
    var inner: NWConnection?
    var pipe: RelayPipe?
    var pendingDescriptor: Int32?
    var success = false
    defer {
      if !success {
        if let pendingDescriptor { Darwin.close(pendingDescriptor) }
        inner?.cancel()
        pipe?.close()
      }
    }
    for try await event in events {
      try Task.checkCancellation()
      switch event {
      case .listening(let port):
        guard inner == nil else { continue }
        let tls = try RelayBinding.tlsOptions(
          pin: Data(SHA256.hash(data: installation)), queue: queue)
        let connection = NWConnection(
          host: .ipv4(.loopback), port: port, using: NWParameters(tls: tls))
        inner = connection
        connection.stateUpdateHandler = { state in
          switch state {
          case .ready: result.yield(.secure)
          case .failed, .cancelled, .waiting: result.finish(throwing: ClientFailure.unavailable)
          default: break
          }
        }
        connection.start(queue: queue)
      case .connected(let peer):
        guard let inner, pipe == nil else {
          peer.cancel()
          continue
        }
        listener.cancel()
        peer.start(queue: queue)
        var sockets = [Int32](repeating: -1, count: 2)
        guard socketpair(AF_UNIX, SOCK_STREAM, 0, &sockets) == 0 else {
          peer.cancel()
          throw ClientFailure.unavailable
        }
        _ = fcntl(sockets[0], F_SETNOSIGPIPE, 1)
        _ = fcntl(sockets[1], F_SETNOSIGPIPE, 1)
        pendingDescriptor = sockets[1]
        let bridge = RelayPipe(inner: inner, peer: peer, socket: sockets[0])
        pipe = bridge
        try bridge.admission.didConnect()
        bridge.run {
          try await RelayCarrier.forward(
            peer: peer, origin: origin, installation: installation, lane: lane)
        }
      case .secure:
        guard let pipe, let inner, let descriptor = pendingDescriptor else {
          throw ClientFailure.unavailable
        }
        let binding = try RelayBinding(inner: inner)
        try Task.checkCancellation()
        // Only create the HTTP/2 writer once the pinned handshake has succeeded.
        // The caller must run the wrapped channel even if cancellation races this return.
        let wrapped = try await HTTP2ClientTransport.WrappedChannel.wrapping(
          config: .defaults { $0.http2.authority = "mac.chapchoo.com" }
        ) { configure in
          try await NIOPipeBootstrap(group: .singletonMultiThreadedEventLoopGroup)
            .takingOwnershipOfDescriptor(inputOutput: descriptor, channelInitializer: configure)
        }
        pipe.run { try await pipe.send() }
        pipe.run { try await pipe.receive() }
        success = true
        return (.local(wrapped, pipe.admission), pipe, binding)
      }
    }
    throw CancellationError()
  }

  private func send() async throws {
    while !Task.isCancelled {
      let data = try await withCheckedThrowingContinuation {
        (result: CheckedContinuation<Data, any Error>) in
        input.async { [self] in
          var bytes = [UInt8](repeating: 0, count: 16_384)
          var count: Int
          repeat {
            count = Darwin.read(socket, &bytes, bytes.count)
          } while count < 0 && errno == EINTR
          if count > 0 {
            result.resume(returning: Data(bytes.prefix(count)))
          } else {
            result.resume(throwing: ClientFailure.unavailable)
          }
        }
      }
      try await inner.sendRelay(data)
    }
  }

  private func receive() async throws {
    while !Task.isCancelled {
      let data = try await inner.receiveRelay()
      try await withCheckedThrowingContinuation { (result: CheckedContinuation<Void, any Error>) in
        output.async { [self] in
          let complete = data.withUnsafeBytes { bytes in
            guard let start = bytes.baseAddress else { return false }
            var offset = 0
            while offset < bytes.count {
              let size = Darwin.write(socket, start.advanced(by: offset), bytes.count - offset)
              if size < 0 && errno == EINTR { continue }
              guard size > 0 else { return false }
              offset += size
            }
            return true
          }
          if complete {
            result.resume()
          } else {
            result.resume(throwing: ClientFailure.unavailable)
          }
        }
      }
    }
  }
}
