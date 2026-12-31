import CryptoKit
import Foundation
import GRPCCore
import Testing

@testable import Chapchoo

@Test
func pairingCodeRequiresAnUnexpiredPinnedInvitation() throws {
  let now = Date(timeIntervalSince1970: 100)
  var value = Chapchoo_Relay_Invitation()
  value.relay = "https://relay.example.com"
  value.installation = P256.Signing.PrivateKey().publicKey.x963Representation
  value.lane = Data(repeating: 7, count: 32)
  value.secret = Data(repeating: 9, count: 32)
  value.expiresAt = 200
  func parse() throws -> MacInvitation {
    try MacInvitation(code: "chapchoo://pair/v1/" + value.serializedData().relayText, now: now)
  }
  let parsed = try parse()
  #expect(parsed.origin.host == "relay.example.com")
  let url = "chapchoo://pair/v1/" + (try value.serializedData()).relayText
  let pasted = try MacInvitation(code: "  \(url)\r\n", now: now)
  #expect(pasted.message == parsed.message)
  for invalid in [
    "012345", "https://relay.example.com", url + "?x", url + "#fragment",
    String(repeating: " ", count: 4096) + url,
  ] {
    #expect(throws: PairingFailure.self) { try MacInvitation(code: invalid, now: now) }
  }
  value.relay = "http://127.0.0.1"
  #expect(throws: PairingFailure.self) { try parse() }
  value.relay = "https://relay.example.com"
  value.expiresAt = 100
  #expect(throws: PairingFailure.self) { try parse() }
  value.expiresAt = 200
  value.secret.removeLast()
  #expect(throws: PairingFailure.self) { try parse() }
}

@Test
func pairedMacIdentityIsIndependentOfRelayAndName() throws {
  let installation = P256.Signing.PrivateKey().publicKey.x963Representation
  let key = MacRegistration(
    installation: installation, registration: Data(repeating: 4, count: 32),
    lane: Data(repeating: 5, count: 32))
  let address = try #require(URL(string: "chapchoo-mac://installation/" + key.id))
  var registry = ConnectionRegistry()
  for host in ["one", "two"] {
    let url = try #require(URL(string: "https://" + host + ".example.com"))
    let destination = VerifiedServer(
      address: address, clientOrigin: url,
      fingerprint: .relayHash(installation), mac: key)
    registry.update(
      SavedServer(
        destination: destination, name: host,
        accounts: [ConnectedAccount(localID: "local")], selectedAccountID: "local"))
  }
  #expect(registry.servers.count == 1)
  #expect(registry.servers.first?.name == "two")
  #expect(registry.servers.first?.isMac == true)
}

private actor ComparisonResult {
  var digits: String?
  func capture(_ value: PairingComparison) { digits = value.digits }
}

@Test(.enabled(if: ProcessInfo.processInfo.environment["CHAPCHOO_RELAY_TEST_CODE"] != nil))
func pairsWithDisposableMac() async throws {
  let code = try #require(ProcessInfo.processInfo.environment["CHAPCHOO_RELAY_TEST_CODE"])
  let invitation = try MacInvitation(code: code)
  let result = ComparisonResult()
  let login = try await VerifiedConnection.pair(
    invite: invitation, phone: "Test iPhone", existingDevice: nil
  ) { value in await result.capture(value) }
  let digits = try #require(await result.digits)
  print("Disposable comparison \(digits)")
  #expect(login.server.name == "Test Mac")
  let workspaces = try await login.connection.workspaces(login.credential)
  let workspace = try #require(workspaces.first)
  let active = await ActiveClient(
    changes: AccountChanges(),
    scope: SessionScope(destination: login.server.destination, accountID: login.account.id),
    account: login.account, workspaces: workspaces, workspace: workspace,
    connection: login.connection, credential: login.credential)
  let agents = try await active.agents()
  #expect(Set(agents.map(\.handle)) == Set(["first-agent", "second-agent"]))
  let catalog = try await active.agentCatalog()
  #expect(catalog.environments.count == 1)
  #expect(!catalog.mascots.isEmpty)
  let connections = try await active.modelConnections()
  #expect(connections.count == 2)
  let agent = try #require(agents.first)
  try await checkAttachedAdmission(active, agent: agent)
  await login.connection.close()
}

// Admit the first piece only. Never dispatch work to a real model from a fixture.
private func checkAttachedAdmission(_ active: ActiveClient, agent: ClientAgent) async throws {
  try await active.connection.call(active.credential) { rpc, headers in
    let api = Chapchoo_Conversations_ChatAttachmentUpload.Client(wrapping: rpc)
    let bytes = Data("test".utf8)
    let receipt: Chapchoo_Conversations_ChatUploadReceipt = try await api.upload(
      metadata: headers, options: VerifiedConnection.deadline
    ) { writer in
      var header = Chapchoo_Conversations_ChatUploadHeader()
      header.agentID = agent.id
      header.displayName = "sample.txt"
      header.declaredBytes = UInt64(bytes.count)
      var frame = Chapchoo_Conversations_ChatUploadFrame()
      frame.part = .header(header)
      try await writer.write(frame)
      frame.part = .content(bytes)
      try await writer.write(frame)
      frame.part = .complete(.init())
      try await writer.write(frame)
    }
    var input = Chapchoo_Conversations_OwnerIndependentInputPiece()
    input.uploadIds = [receipt.uploadID]
    input.piece.agentID = agent.id
    input.piece.conversationID = receipt.conversationID
    input.piece.requestID = UUID().uuidString
    input.piece.target.target = .notStarted(.init())
    input.piece.content = Data("a".utf8)
    input.piece.totalBytes = 2
    let chats = Chapchoo_Conversations_Conversations.Client(wrapping: rpc)
    var legacy = Chapchoo_Conversations_OwnerAttachedInputPiece()
    legacy.piece = input.piece
    legacy.uploadIds = input.uploadIds
    do {
      _ = try await chats.submitAttachedInput(
        legacy, metadata: headers, options: VerifiedConnection.deadline)
      Issue.record("Legacy Chat submission reached the live paired writer")
    } catch let error as RPCError {
      #expect(error.code == .failedPrecondition)
    }
    let progress: Chapchoo_Conversations_OwnerInputProgress =
      try await chats.submitIndependentInput(
        input, metadata: headers, options: VerifiedConnection.deadline)
    #expect(progress.uploading.nextOffset == 1)
  }
}
