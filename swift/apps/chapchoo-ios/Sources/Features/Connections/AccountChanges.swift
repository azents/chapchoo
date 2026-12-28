import Foundation
import GRPCCore
import Observation

/// Each reader has one pending refresh. Filtering happens before coalescing,
/// so noise for a different Agent cannot displace a required refresh.
@MainActor
@Observable
final class AccountChanges {
  enum Target {
    case navigation
    case notifications
    case catalog
    case membership
    case agent(String)

    func matches(_ change: Chapchoo_Accounts_ClientChange) -> Bool {
      switch change.scope {
      case .ready, .account: return true
      case .catalog:
        if case .membership = self { return false }
        return true
      case .agent, .chat:
        switch self {
        case .agent(let id): return change.agentIds.contains(id)
        case .navigation: return change.scope == .agent
        case .notifications: return true
        case .membership, .catalog: return false
        }
      default: return false
      }
    }
  }

  @ObservationIgnored private var listeners: [UUID: (Target, AsyncStream<Void>.Continuation)] = [:]
  @ObservationIgnored private var owner: UUID?
  private(set) var connected = false

  func updates(_ target: Target, initial: Bool = true) -> AsyncStream<Void> {
    let id = UUID()
    let pair = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingNewest(1))
    pair.continuation.onTermination = { [weak self] _ in
      Task { @MainActor in self?.listeners[id] = nil }
    }
    listeners[id] = (target, pair.continuation)
    if initial { pair.continuation.yield(()) }
    return pair.stream
  }

  func begin() -> UUID {
    let next = UUID()
    owner = next
    connected = false
    return next
  }

  func end(_ attempt: UUID) {
    if owner == attempt {
      owner = nil
      connected = false
    }
  }

  func receive(_ change: Chapchoo_Accounts_ClientChange, attempt: UUID) throws {
    try Task.checkCancellation()
    guard owner == attempt else { throw CancellationError() }
    guard change.agentIds.count <= 256,
      change.agentIds.allSatisfy({ !$0.isEmpty && $0.utf8.count <= 128 })
    else {
      throw ClientFailure.invalidResponse
    }
    switch change.scope {
    case .ready where !connected && change.agentIds.isEmpty: connected = true
    case .account, .catalog:
      guard connected && change.agentIds.isEmpty else { throw ClientFailure.invalidResponse }
    case .agent, .chat:
      guard connected && !change.agentIds.isEmpty else { throw ClientFailure.invalidResponse }
    default: throw ClientFailure.invalidResponse
    }
    for (target, stream) in listeners.values where target.matches(change) { stream.yield(()) }
  }

  func watch(_ active: ActiveClient, session: ClientModel) async {
    var delay = 500
    while !Task.isCancelled && session.isCurrent(active) {
      let attempt = begin()
      let start = ContinuousClock.now
      do {
        if await active.connection.needsNewTransport {
          try await session.replaceClosedTransport(active)
          guard active.isMac, session.isCurrent(active), owner == attempt else {
            end(attempt)
            return
          }
        }
        try await active.connection.call(active.credential) { rpc, headers in
          try await Chapchoo_Accounts_ClientChanges.Client(wrapping: rpc)
            .watch(.init(), metadata: headers) { response in
              for try await change in response.messages {
                try await self.receive(change, attempt: attempt)
              }
            }
        }
      } catch ClientFailure.serverChanged {
        if owner == attempt && !Task.isCancelled { session.reconnect(active) }
        end(attempt)
        return
      } catch ClientFailure.sessionExpired {
        if owner == attempt && !Task.isCancelled { session.reauthenticate(active) }
        end(attempt)
        return
      } catch {
        // EOF, cancellation and a reported gap all retire this registration.
      }
      guard owner == attempt else { return }
      if connected && start.duration(to: .now) >= .seconds(10) { delay = 500 }
      end(attempt)
      do { try await Task.sleep(for: .milliseconds(delay)) } catch { return }
      delay = min(delay * 2, 15000)
    }
  }
}
