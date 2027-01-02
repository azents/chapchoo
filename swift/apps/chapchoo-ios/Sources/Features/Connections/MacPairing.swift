import CryptoKit
import Foundation
import GRPCCore

struct MacRegistration: Codable, Hashable, Sendable {
  let installation: Data
  let registration: Data
  let lane: Data

  var id: String { Data.relayHash(installation).relayText }
}

struct MacAccess: Codable, Sendable {
  let device: Data
  let registration: MacRegistration
}

struct PairingComparison: Sendable {
  let name: String
  let digits: String
}

enum PairingFailure: String, LocalizedError {
  case invalidCode
  case expired
  case denied
  case removed
  case missingAccess
  case damagedKey
  case relay
  case timedOut
  case verification

  var errorDescription: String? {
    switch self {
    case .invalidCode:
      String(localized: "Use the pairing URL or QR code from Paired devices on your Mac.")
    case .expired:
      String(localized: "This invitation expired. Create a new invitation on your Mac.")
    case .denied: String(localized: "Pairing was not approved. Try again with a new invitation.")
    case .removed: String(localized: "Access was removed on this Mac. Pair again to reconnect.")
    case .missingAccess:
      String(
        localized: "The saved pairing for this Mac is missing or invalid. Pair this Mac again.")
    case .damagedKey:
      String(
        localized: "The pairing key is damaged. Remove this Mac from Servers before pairing again.")
    case .relay:
      String(localized: "Could not establish a secure connection to the Mac through the relay.")
    case .timedOut:
      String(localized: "The connection to the Mac timed out. Try again.")
    case .verification:
      String(localized: "Could not verify the pairing with this Mac. Try again.")
    }
  }
}

enum MacPairingRequest: Sendable {
  case invitation(String)
  case verify(PendingMac)
}

struct MacInvitation: Sendable {
  let message: Chapchoo_Relay_Invitation
  let origin: ServerAddress

  init(code: String, now: Date = Date()) throws {
    let prefix = "chapchoo://pair/v1/"
    guard code.utf8.count <= 4096 else { throw PairingFailure.invalidCode }
    let code = code.trimmingCharacters(in: .whitespacesAndNewlines)
    guard code.hasPrefix(prefix) else { throw PairingFailure.invalidCode }
    let text = String(code.dropFirst(prefix.count))
    let encoded =
      text.replacingOccurrences(of: "-", with: "+")
      .replacingOccurrences(of: "_", with: "/")
      + String(repeating: "=", count: (4 - text.count % 4) % 4)
    guard let bytes = Data(base64Encoded: encoded), bytes.relayText == text,
      let parsed = try? Chapchoo_Relay_Invitation(serializedBytes: bytes),
      parsed.secret.count == 32, parsed.lane.count == 32, parsed.installation.count == 65,
      (try? P256.Signing.PublicKey(x963Representation: parsed.installation)) != nil,
      let origin = try? ServerAddress(parsed.relay, originOnly: true), !origin.isLocalHTTP
    else { throw PairingFailure.invalidCode }
    guard Double(parsed.expiresAt) > now.timeIntervalSince1970 else { throw PairingFailure.expired }
    message = parsed
    self.origin = origin
  }

  func claim(
    key: P256.Signing.PrivateKey, binding: RelayBinding,
    challenge: Chapchoo_Relay_Challenge, phone: String
  ) throws
    -> (Chapchoo_Relay_DeviceProof, PairingComparison, MacRegistration)
  {
    guard !challenge.macName.isEmpty, challenge.macName.utf8.count <= 128 else {
      throw ClientFailure.invalidResponse
    }
    var proof = Chapchoo_Relay_DeviceProof()
    proof.name = phone
    proof.publicKey = key.publicKey.x963Representation
    proof.secret = message.secret
    let digest = Data.relayHash(
      Data("chapchoo.relay.invite.v1\0".utf8), message.installation,
      message.lane, message.secret, proof.publicKey, .relayHash(Data(challenge.macName.utf8)),
      .relayHash(Data(phone.utf8)))
    proof.signature = try binding.proof(key: key, registration: digest, challenge: challenge.nonce)
    let code = Data.relayHash(
      Data("chapchoo.relay.compare.v1\0".utf8), digest, challenge.nonce, proof.signature)
    let digits = code.prefix(4).reduce(UInt32(0)) { ($0 << 8) | UInt32($1) } % 1_000_000
    let registration = MacRegistration(
      installation: message.installation,
      registration: .relayHash(Data("chapchoo.relay.registration.v1\0".utf8), digest),
      lane: .relayHash(Data("chapchoo.relay.lane.v1\0".utf8), digest))
    return (
      proof, PairingComparison(name: challenge.macName, digits: String(format: "%06u", digits)),
      registration
    )
  }
}

// Retained only by the pairing sheet until success, cancellation or rescan.
struct PendingMac: Sendable {
  let origin: ServerAddress
  let access: MacAccess
  let name: String

  func verify() async throws -> MacLogin {
    try await VerifiedConnection.connectMac(origin: origin, access: access, name: name)
  }
}

struct MacLogin: Sendable {
  let server: SavedServer
  let account: ConnectedAccount
  let credential: SessionCredential
  let connection: VerifiedConnection
}

extension VerifiedConnection {
  static func pair(
    invite: MacInvitation, phone: String, existingDevice: Data?,
    pending: @Sendable (PendingMac) async -> Void = { _ in },
    display: @Sendable (PairingComparison) async -> Void
  ) async throws -> MacLogin {
    let key =
      try existingDevice.map { try P256.Signing.PrivateKey(rawRepresentation: $0) }
      ?? P256.Signing.PrivateKey()
    let (transport, pipe, binding) = try await RelayPipe.open(
      origin: invite.origin,
      installation: invite.message.installation, lane: invite.message.lane)
    let rpc = RPC(transport: transport)
    let task = Task { try await rpc.runConnections() }
    defer {
      task.cancel()
      pipe.close()
    }
    let api = Chapchoo_Relay_Pairing.Client(wrapping: rpc)
    let challenge: Chapchoo_Relay_Challenge = try await api.begin(.init(), options: deadline)
    let (proof, comparison, expected) = try invite.claim(
      key: key, binding: binding, challenge: challenge, phone: phone)
    await display(comparison)
    try Task.checkCancellation()
    var options = CallOptions.defaults
    options.timeout = .seconds(125)
    do {
      let session: Chapchoo_Relay_Session = try await api.prove(proof, options: options)
      guard session.registration == expected.registration, session.lane == expected.lane,
        !session.removed
      else {
        throw PairingFailure.denied
      }
    } catch let error as RPCError {
      try Task.checkCancellation()
      if error.code == .permissionDenied { throw PairingFailure.denied }
      if error.code == .deadlineExceeded { throw PairingFailure.expired }
      // A missing reply can only be reconciled by proving the same key.
    }
    pipe.close()
    let access = MacAccess(device: key.rawRepresentation, registration: expected)
    let attempt = PendingMac(origin: invite.origin, access: access, name: comparison.name)
    await pending(attempt)
    return try await attempt.verify()
  }

  static func connectMac(origin: ServerAddress, access: MacAccess, name: String) async throws
    -> MacLogin
  {
    let expected = access.registration
    let key: P256.Signing.PrivateKey
    do {
      key = try P256.Signing.PrivateKey(rawRepresentation: access.device)
    } catch {
      throw PairingFailure.damagedKey
    }
    let (transport, pipe, binding) = try await RelayPipe.open(
      origin: origin,
      installation: expected.installation, lane: expected.lane)
    let rpc = RPC(transport: transport)
    let connection = VerifiedConnection(transport: transport, rpc: rpc, pipe: pipe)
    do {
      let api = Chapchoo_Relay_Pairing.Client(wrapping: rpc)
      let challenge: Chapchoo_Relay_Challenge = try await api.begin(.init(), options: deadline)
      var proof = Chapchoo_Relay_DeviceProof()
      proof.registration = expected.registration
      proof.publicKey = key.publicKey.x963Representation
      proof.signature = try binding.proof(
        key: key, registration: proof.registration, challenge: challenge.nonce)
      let session: Chapchoo_Relay_Session = try await api.prove(proof, options: deadline)
      guard session.registration == expected.registration, session.lane == expected.lane else {
        throw ClientFailure.invalidResponse
      }
      guard !session.removed else { throw PairingFailure.removed }
      guard !session.accountID.isEmpty, !session.teamID.isEmpty,
        let address = URL(string: "chapchoo-mac://installation/" + expected.id)
      else { throw ClientFailure.invalidResponse }
      let destination = VerifiedServer(
        address: address, clientOrigin: origin.url,
        fingerprint: .relayHash(expected.installation), mac: expected)
      try Task.checkCancellation()
      await connection.admitMac(destination, team: session.teamID)
      let account = ConnectedAccount(localID: session.accountID)
      return MacLogin(
        server: SavedServer(
          destination: destination, name: name,
          accounts: [account], selectedAccountID: account.id), account: account,
        credential: SessionCredential(mac: access), connection: connection)
    } catch {
      await connection.close()
      try Task.checkCancellation()
      if let rpc = error as? RPCError {
        if rpc.code == .deadlineExceeded { throw PairingFailure.timedOut }
        throw PairingFailure.verification
      }
      if error is RelayBinding.Failure { throw PairingFailure.verification }
      throw error
    }
  }
}
