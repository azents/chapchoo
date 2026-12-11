import Darwin
import GRPCCore
import GRPCNIOTransportHTTP2TransportServices
import NIOCore
import NIOHTTP2
import NIOPosix
import Synchronization

struct LocalPeerResolver: Sendable {
  func addresses(host: String, port: Int) async throws -> [NIOCore.SocketAddress] {
    try await NIOThreadPool.singleton.runIfActive {
      var entries: UnsafeMutablePointer<addrinfo>?
      var hints = addrinfo()
      hints.ai_family = AF_UNSPEC
      hints.ai_socktype = SOCK_STREAM
      guard getaddrinfo(host, String(port), &hints, &entries) == 0, let first = entries
      else { throw ClientFailure.unavailable }
      defer { freeaddrinfo(first) }
      var current: UnsafeMutablePointer<addrinfo>? = first
      var result: [NIOCore.SocketAddress] = []
      while let entry = current {
        let info = entry.pointee
        defer { current = info.ai_next }
        guard let address = info.ai_addr else { continue }
        let numeric: NIOCore.SocketAddress
        switch info.ai_family {
        case AF_INET:
          numeric = .init(UnsafeRawPointer(address).load(as: sockaddr_in.self))
        case AF_INET6:
          numeric = .init(UnsafeRawPointer(address).load(as: sockaddr_in6.self))
        default:
          continue
        }
        if Self.permits(numeric), !result.contains(numeric) { result.append(numeric) }
      }
      guard !result.isEmpty else { throw ClientFailure.localPeerRequired }
      return result
    }
  }

  static func permits(_ address: NIOCore.SocketAddress) -> Bool {
    switch address {
    case .v4(let socket):
      return permitsIPv4(socket.address.sin_addr.s_addr.bigEndian)
    case .v6(let socket):
      let bytes = withUnsafeBytes(of: socket.address.sin6_addr) { Array($0) }
      if bytes.prefix(15).allSatisfy({ $0 == 0 }), bytes.last == 1 { return true }
      if bytes.prefix(10).allSatisfy({ $0 == 0 }), bytes[10...11].allSatisfy({ $0 == 255 }) {
        let ipv4 = bytes.suffix(4).reduce(UInt32(0)) { ($0 << 8) | UInt32($1) }
        return permitsIPv4(ipv4)
      }
      return bytes[0] & 0xfe == 0xfc || (bytes[0] == 0xfe && bytes[1] & 0xc0 == 0x80)
    case .unixDomainSocket:
      return false
    }
  }

  private static func permitsIPv4(_ address: UInt32) -> Bool {
    address >> 24 == 10 || address >> 24 == 127 || address >> 20 == 0xac1
      || address >> 16 == 0xc0a8 || address >> 16 == 0xa9fe
  }
}

final class LocalSocketAdmission: Sendable {
  private enum State: Sendable { case initializing, open, closed }
  private let state = Mutex(State.initializing)
  private let closure = AsyncStream<Void>.makeStream()

  var open: Bool { state.withLock { $0 == .open } }

  func didConnect() throws {
    try state.withLock { state in
      guard state == .initializing else { throw ClientFailure.unavailable }
      state = .open
    }
  }

  func close() {
    state.withLock { $0 = .closed }
    closure.continuation.finish()
  }

  func waitForClosure() async {
    for await _ in closure.stream {}
  }
}

private final class LocalSocketObserver: ChannelInboundHandler, Sendable {
  typealias InboundIn = HTTP2Frame
  private let admission: LocalSocketAdmission

  init(admission: LocalSocketAdmission) { self.admission = admission }

  func channelRead(context: ChannelHandlerContext, data: NIOAny) {
    if case .goAway = unwrapInboundIn(data).payload { admission.close() }
    context.fireChannelRead(data)
  }

  func channelInactive(context: ChannelHandlerContext) {
    admission.close()
    context.fireChannelInactive()
  }
}

enum ServerTransport: ClientTransport {
  typealias Bytes = GRPCNIOTransportBytes

  case secure(HTTP2ClientTransport.TransportServices)
  case local(HTTP2ClientTransport.WrappedChannel, LocalSocketAdmission)

  static func connect(to origin: ServerAddress, resolver: LocalPeerResolver) async throws -> Self {
    if !origin.isLocalHTTP {
      let defaultPort = origin.port == 443 ? nil : origin.port
      return try .secure(
        .init(
          target: .dns(host: origin.host, port: defaultPort),
          transportSecurity: .tls,
          config: .defaults { $0.http2.authority = origin.authority }
        ))
    }
    let addresses = try await resolver.addresses(host: origin.host, port: origin.port)
    for address in addresses {
      try Task.checkCancellation()
      do {
        return try await connectLocal(origin: origin, address: address)
      } catch is CancellationError {
        throw CancellationError()
      } catch {
        continue
      }
    }
    throw ClientFailure.unavailable
  }

  private static func connectLocal(origin: ServerAddress, address: NIOCore.SocketAddress)
    async throws -> Self
  {
    let admission = LocalSocketAdmission()
    let transport = try await HTTP2ClientTransport.WrappedChannel.wrapping(
      config: .defaults { $0.http2.authority = origin.authority }
    ) { configure in
      let channel = try await ClientBootstrap(group: .singletonMultiThreadedEventLoopGroup)
        .connectTimeout(.seconds(3))
        .connect(to: address) { channel in
          configure(channel).flatMapThrowing { configured in
            let pipeline = channel.pipeline.syncOperations
            let decoder = try pipeline.context(handlerType: NIOHTTP2Handler.self)
            try pipeline.addHandler(
              LocalSocketObserver(admission: admission), position: .after(decoder.handler))
            return configured
          }
        }
      guard let peer = channel.channel.remoteAddress, peer == address,
        LocalPeerResolver.permits(peer)
      else {
        try await channel.channel.close()
        throw ClientFailure.localPeerRequired
      }
      do {
        try Task.checkCancellation()
        try admission.didConnect()
      } catch {
        try await channel.channel.close()
        throw error
      }
      return channel
    }
    return .local(transport, admission)
  }

  var isOpen: Bool {
    switch self {
    case .secure: true
    case .local(_, let admission): admission.open
    }
  }

  var retryThrottle: RetryThrottle? { nil }

  func connect() async throws {
    switch self {
    case .secure(let transport): try await transport.connect()
    case .local(let transport, let admission):
      defer { admission.close() }
      try await transport.connect()
    }
  }

  func beginGracefulShutdown() {
    switch self {
    case .secure(let transport): transport.beginGracefulShutdown()
    case .local(let transport, let admission):
      admission.close()
      transport.beginGracefulShutdown()
    }
  }

  func config(forMethod _: MethodDescriptor) -> MethodConfig? { nil }

  func withStream<Result: Sendable>(
    descriptor: MethodDescriptor, options: CallOptions,
    _ body: (RPCStream<Inbound, Outbound>, ClientContext) async throws -> Result
  ) async throws -> Result {
    switch self {
    case .secure(let transport):
      return try await transport.withStream(descriptor: descriptor, options: options, body)
    case .local(let transport, let admission):
      guard admission.open else {
        throw RPCError(code: .unavailable, message: "Local connection closed")
      }
      return try await transport.withStream(descriptor: descriptor, options: options, body)
    }
  }
}
