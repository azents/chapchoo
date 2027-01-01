import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2TransportServices
import GRPCProtobuf
import SwiftProtobuf
import Synchronization
import XCTest

private final class ActivityAvailability: Sendable {
  let work = Mutex<Chapchoo_Conversations_ConversationWorkSummary?>(nil)
  let voiceReady = Mutex(false)
  let attempts = Mutex(0)
  let unavailable = Mutex(false)
  let notificationsUnavailable = Mutex(true)
  let notificationAttempts = Mutex(0)
  let submittedID = Mutex<String?>(nil)
  let historyReads = Mutex(0)
  let replies = Mutex<[String]>([])
  let systemPrompt = Mutex("")
  let observers = Mutex<[UUID: AsyncStream<Void>.Continuation]>([:])

  func changed() {
    let observers = self.observers.withLock { Array($0.values) }
    for observer in observers { observer.yield(()) }
  }
  let reauthenticate = Mutex<String?>(nil)
}

private struct ConnectedChatFixture: RegistrableRPCService {
  static let agent = "Chapchoo"
  static let otherAgent = "Corgi"
  static let alternateAgent = "Bichon"
  static let history = (1...31).map { "Past message \($0)" }
  static let body = "The full message includes its final sentence."
  static let historyMessage = "Fixture: check the workspace"
  static let historyCommand = "pwd"
  static let email = "alex@example.invalid"
  static let otherEmail = "sam@example.invalid"
  let availability: ActivityAvailability
  var fingerprint: UInt8 = 19

  func registerMethods<Transport: GRPCCore.ServerTransport>(with router: inout RPCRouter<Transport>)
  {
    typealias Empty = Google_Protobuf_Empty
    typealias Accounts = Chapchoo_Accounts_Authentication.Method
    typealias Agents = Chapchoo_Computers_Agents.Method
    typealias Chat = Chapchoo_Conversations_Conversations.Method

    router.registerHandler(
      forMethod: Chapchoo_Accounts_ClientChanges.Method.Watch.descriptor,
      deserializer: ProtobufDeserializer<Empty>(),
      serializer: ProtobufSerializer<Chapchoo_Accounts_ClientChange>()
    ) { stream, _ in
      _ = try Self.authorize(stream.metadata)
      _ = try await ServerRequest(stream: stream)
      return StreamingServerResponse(metadata: [:]) { writer in
        let id = UUID()
        let pair = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingNewest(1))
        availability.observers.withLock { $0[id] = pair.continuation }
        defer { availability.observers.withLock { $0[id] = nil } }
        var change = Chapchoo_Accounts_ClientChange()
        change.scope = .ready
        try await writer.write(change)
        change.scope = .account
        try await withRPCCancellationHandler {
          for await _ in pair.stream { try await writer.write(change) }
        } onCancelRPC: {
          pair.continuation.finish()
        }
        return [:]
      }
    }

    Self.unary(&router, Accounts.Methods.descriptor, Empty.self, requiresSession: false) { _ in
      var methods = Chapchoo_Accounts_LoginMethods()
      methods.password = true
      return methods
    }
    Self.unary(
      &router, Chapchoo_Accounts_ClientInstallation.Method.GetFingerprint.descriptor,
      Empty.self, requiresSession: false
    ) { _ in
      var result = Chapchoo_Accounts_InstallationFingerprint()
      result.fingerprint = Data(repeating: fingerprint, count: 16)
      return result
    }
    Self.unary(
      &router, Accounts.PasswordLogin.descriptor, Chapchoo_Accounts_PasswordLoginRequest.self,
      requiresSession: false
    ) { request in
      guard [Self.email, Self.otherEmail].contains(request.email),
        request.password == "synthetic-test"
      else { throw Self.unauthenticated }
      var result = Chapchoo_Accounts_AuthSession()
      result.user = Self.account(email: request.email)
      result.token = Self.token(for: request.email)
      result.expiresAt = Google_Protobuf_Timestamp(date: Date().addingTimeInterval(3600))
      return result
    }
    Self.unaryWithMetadata(&router, Accounts.Identity.descriptor, Empty.self) { _, metadata in
      let email = try Self.authorize(metadata)
      let expired = availability.reauthenticate.withLock { requested in
        guard requested == email else { return false }
        requested = nil
        return true
      }
      if expired { throw Self.unauthenticated }
      return Self.account(email: email)
    }
    Self.unary(&router, Accounts.Logout.descriptor, Empty.self) { _ in Empty() }
    Self.unary(&router, Chapchoo_Accounts_TeamManagement.Method.ListTeams.descriptor, Empty.self) {
      _ in
      var team = Chapchoo_Accounts_Team()
      team.id = "fixture-workspace"
      team.name = "Fixture Workspace"
      team.kind = .personal
      var response = Chapchoo_Accounts_Teams()
      response.items = [team]
      return response
    }
    Self.unaryWithMetadata(
      &router, Agents.List.descriptor, Chapchoo_Computers_AgentListRequest.self
    ) { input, metadata in
      let email = try Self.authorize(metadata)
      try Self.validateComputerPage(input.page)
      guard input.teamID == "fixture-workspace" else {
        throw RPCError(code: .permissionDenied, message: "Wrong workspace")
      }
      var response = Chapchoo_Computers_AgentList()
      if email == Self.otherEmail {
        response.items = [
          Self.fixtureAgent(
            id: "fixture-alternate", name: Self.alternateAgent,
            mascot: "02-bichon")
        ]
      } else if fingerprint != 19 {
        response.items = [Self.otherAgentRecord]
      } else {
        response.items = [Self.agentRecord, Self.otherAgentRecord]
      }
      return response
    }
    Self.unary(
      &router, Chapchoo_Computers_ProviderCatalog.Method.List.descriptor,
      Chapchoo_Computers_Page.self
    ) { page in
      try Self.validateComputerPage(page)
      var provider = Chapchoo_Computers_ProviderChoice()
      provider.id = "fixture-provider"
      provider.name = "Fixture Cloud"
      var response = Chapchoo_Computers_ProviderChoices()
      response.items = [provider]
      return response
    }
    Self.unary(&router, Agents.ListProfileImages.descriptor, Chapchoo_Computers_Page.self) { page in
      try Self.validateComputerPage(page)
      var profile = Chapchoo_Computers_AgentProfileImage()
      profile.id = "fixture-profile"
      profile.internalName = "Retriever"
      profile.assetKey = "01-retriever"
      var response = Chapchoo_Computers_AgentProfileImages()
      response.items = [profile]
      return response
    }
    Self.unary(
      &router, Chapchoo_Authentication_Authentications.Method.List.descriptor,
      Chapchoo_Authentication_ListRequest.self
    ) { request in
      guard case .personal = request.scope.owner else {
        throw RPCError(code: .permissionDenied, message: "Wrong connection scope")
      }
      var model = Chapchoo_Authentication_Authentication()
      model.id = "fixture-model"
      model.name = "Fixture Connection"
      var response = Chapchoo_Authentication_AuthenticationList()
      response.items = [model]
      return response
    }
    Self.unary(&router, Agents.Get.descriptor, Chapchoo_Computers_AgentRequest.self) { input in
      switch input.agentID {
      case "fixture-agent":
        var agent = Self.agentRecord
        if availability.voiceReady.withLock({ $0 }) { agent.computer.connector = .connected }
        return agent
      case "fixture-corgi": return Self.otherAgentRecord
      default: throw RPCError(code: .notFound, message: "Unknown Agent")
      }
    }
    Self.unary(&router, Agents.GetGitHubPat.descriptor, Chapchoo_Computers_AgentRequest.self) { _ in
      Chapchoo_Computers_AgentGitHubPatSelection()
    }
    Self.unary(&router, Agents.GetGitHubApp.descriptor, Chapchoo_Computers_AgentRequest.self) { _ in
      Chapchoo_Computers_AgentGitHubAppSelection()
    }
    Self.unary(
      &router, Agents.ListGitHubPatGrants.descriptor, Chapchoo_Computers_GitHubPatPageRequest.self
    ) { _ in
      Chapchoo_Computers_GitHubPatGrants()
    }
    Self.unary(
      &router, Agents.GetSystemPrompt.descriptor, Chapchoo_Computers_AgentRequest.self
    ) { input in
      guard input.agentID == "fixture-agent" else {
        throw RPCError(code: .notFound, message: "Unknown Agent")
      }
      var response = Chapchoo_Computers_SystemPrompt()
      response.content = availability.systemPrompt.withLock { $0 }
      return response
    }
    Self.unary(
      &router, Agents.SaveSystemPrompt.descriptor, Chapchoo_Computers_SaveSystemPromptRequest.self
    ) { input in
      guard input.agentID == "fixture-agent" else {
        throw RPCError(code: .notFound, message: "Unknown Agent")
      }
      availability.systemPrompt.withLock { $0 = input.content }
      var response = Chapchoo_Computers_SystemPrompt()
      response.content = input.content
      return response
    }
    Self.unary(
      &router, Chat.Current.descriptor, Chapchoo_Conversations_OwnerConversationRequest.self
    ) {
      _ in
      var value = Chapchoo_Conversations_OwnerConversation()
      value.conversation.conversationID = "fixture-conversation"
      value.conversation.snapshotID = "fixture-snapshot"
      value.conversation.status = .ready
      value.attachmentUploadAvailable = true
      if let work = availability.work.withLock({ $0 }) { value.work = work }
      if availability.voiceReady.withLock({ $0 }) {
        value.conversation.nativeSessionID = "fixture-native"
      }
      return value
    }
    Self.unary(
      &router, Chat.CallLease.descriptor, Chapchoo_Conversations_OwnerCallLeaseRequest.self
    ) { _ in
      availability.attempts.withLock { $0 += 1 }
      var result = Chapchoo_Conversations_OwnerCallLeaseResult()
      result.outcome = .busy(.init())
      return result
    }
    Self.unary(&router, Chat.Records.descriptor, Chapchoo_Conversations_OwnerRecordsRequest.self) {
      request in
      try Self.validateHistorySource(request.source)
      var region = Chapchoo_Conversations_RecordRegion()
      if !request.hasBefore {
        region.records = [
          Self.historyRecord(.tool, nativeID: "tool", ordinal: 2),
          Self.historyRecord(.user, nativeID: "user", ordinal: 1),
        ]
      }
      return region
    }
    Self.unary(&router, Chat.Fields.descriptor, Chapchoo_Conversations_OwnerFieldsRequest.self) {
      request in
      try Self.validateHistorySource(request.source)
      var result = Chapchoo_Conversations_RecordFields()
      result.fields = Self.historyFields(request.nativeID).map { field, bytes in
        var metadata = Chapchoo_Conversations_FieldMetadata()
        metadata.field = field
        metadata.totalBytes = Int64(bytes.count)
        metadata.updatedOrdinal = 2
        return metadata
      }
      return result
    }
    Self.unary(&router, Chat.ReadField.descriptor, Chapchoo_Conversations_OwnerFieldRead.self) {
      request in
      try Self.validateHistorySource(request.record.source)
      guard request.updatedOrdinal == 2,
        let body = Self.historyFields(request.record.nativeID)
          .first(where: { $0.0 == request.field })?.1,
        request.offset <= body.count
      else { throw RPCError(code: .invalidArgument, message: "Unknown history field") }
      var chunk = Chapchoo_Conversations_FieldChunk()
      chunk.offset = request.offset
      chunk.totalBytes = Int64(body.count)
      let start = Int(request.offset)
      chunk.content = body.subdata(in: start..<min(start + Int(request.length), body.count))
      return chunk
    }
    Self.unary(
      &router, Chat.SubmitIndependentInput.descriptor,
      Chapchoo_Conversations_OwnerIndependentInputPiece.self
    ) { request in
      let input = request.piece
      var receipt = Chapchoo_Conversations_InputAcceptance()
      availability.submittedID.withLock { $0 = input.requestID }
      receipt.id = "fixture-queued"
      receipt.requestID = input.requestID
      receipt.conversationID = input.conversationID
      receipt.target = input.target
      receipt.expiresAt = Int64(Date().timeIntervalSince1970 * 1000) + 300_000
      receipt.lineageID = receipt.id
      var result = Chapchoo_Conversations_OwnerInputProgress()
      result.outcome = .accepted(receipt)
      return result
    }
    Self.unary(&router, Chat.Inputs.descriptor, Chapchoo_Conversations_OwnerInputsRequest.self) {
      _ in
      if availability.unavailable.withLock({ $0 }) {
        throw RPCError(code: .unavailable, message: "Fixture activity read unavailable")
      }
      return Chapchoo_Conversations_RetainedInputs()
    }
    Self.unary(
      &router, Chat.ReadNotificationState.descriptor,
      Chapchoo_Conversations_NotificationStateRequest.self
    ) { request in
      availability.notificationAttempts.withLock { $0 += 1 }
      if availability.notificationsUnavailable.withLock({ $0 }) {
        throw RPCError(code: .unavailable, message: "Fixture notification state unavailable")
      }
      let agents = request.hasAgentID ? [request.agentID] : ["fixture-agent", "fixture-corgi"]
      var page = Chapchoo_Conversations_NotificationStatePage()
      page.agents = agents.prefix(Int(request.limit)).map { id in
        var state = Chapchoo_Conversations_AgentNotificationState()
        state.agentID = id
        state.conversationID = "fixture-conversation"
        let count =
          id == "fixture-corgi" ? 1 : Int64(1 + availability.replies.withLock { $0.count })
        state.readThrough = Int64(Self.history.count)
        if id == "fixture-corgi" {
          state.firstUnread.order = state.readThrough + 1
          state.firstUnread.receiptID = "fixture-message-\(state.firstUnread.order)"
          state.unreadCount = count
        } else {
          state.readThrough += count
        }
        return state
      }
      return page
    }
    router.registerHandler(
      forMethod: Chat.ReadMessagePage.descriptor,
      deserializer: ProtobufDeserializer<Chapchoo_Conversations_OwnerMessagesRequest>(),
      serializer: ProtobufSerializer<Chapchoo_Conversations_MessagePageFrame>()
    ) { stream, _ in
      _ = try Self.authorize(stream.metadata)
      let input = try await ServerRequest(stream: stream).message
      guard ["fixture-agent", "fixture-corgi"].contains(input.scope.agentID),
        input.teamID == "fixture-workspace"
      else {
        throw RPCError(code: .permissionDenied, message: "Wrong transcript scope")
      }
      guard (1...25).contains(input.limit) else {
        throw RPCError(code: .invalidArgument, message: "Invalid transcript page size")
      }
      let replies =
        input.scope.agentID == "fixture-corgi" ? [] : availability.replies.withLock { $0 }
      let messages = Self.history + [Self.body] + replies
      let head = input.cachedHead
      let verified =
        input.hasCachedHead && head.order > 0 && head.order <= Int64(messages.count)
        && head.receiptID == "fixture-message-\(head.order)"
      let range: Range<Int>
      if case .before(let order) = input.window {
        availability.historyReads.withLock { $0 += 1 }
        let end = Int(order) - 1
        let size = end == Self.history.count ? 1 : 20
        range = max(0, end - size)..<end
      } else {
        range = (verified ? Int(head.order) : Self.history.count)..<messages.count
      }
      let page = messages[range].indices.map { ($0, messages[$0]) }
      return StreamingServerResponse(metadata: [:]) { writer in
        var header = Chapchoo_Conversations_MessageRegion()
        header.conversationID = "fixture-conversation"
        header.through = Int64(messages.count)
        header.cacheVerified = verified
        header.messages = page.map { offset, text in
          var message = Chapchoo_Conversations_MessageMetadata()
          message.receiptOrder = Int64(offset + 1)
          message.id = "fixture-message-\(message.receiptOrder)"
          message.role = .agent
          if text == Self.body {
            message.attachments = ["note.pdf", "image.png", "data.csv"].map { name in
              var file = Chapchoo_Conversations_MessageAttachment()
              file.id = name
              file.displayName = name
              return file
            }
          }
          if text == "Hi", let request = availability.submittedID.withLock({ $0 }) {
            message.role = .user
            message.sourceInputRequestID = request
            message.sourceInputID = "fixture-queued"
          }
          message.totalBytes = Int64(text.utf8.count)
          return message
        }
        var frame = Chapchoo_Conversations_MessagePageFrame()
        frame.region = header
        try await writer.write(frame)
        for (_, text) in page {
          var body = Chapchoo_Conversations_FieldChunk()
          body.content = Data(text.utf8)
          body.totalBytes = Int64(body.content.count)
          frame.body = body
          try await writer.write(frame)
        }
        return [:]
      }
    }
  }

  private static func unary<Transport: GRPCCore.ServerTransport, Input: Message, Output: Message>(
    _ router: inout RPCRouter<Transport>, _ method: MethodDescriptor, _ input: Input.Type,
    requiresSession: Bool = true, handler: @Sendable @escaping (Input) throws -> Output
  ) {
    unaryWithMetadata(&router, method, input) { message, metadata in
      if requiresSession { _ = try authorize(metadata) }
      return try handler(message)
    }
  }

  private static func unaryWithMetadata<
    Transport: GRPCCore.ServerTransport, Input: Message, Output: Message
  >(
    _ router: inout RPCRouter<Transport>, _ method: MethodDescriptor, _ input: Input.Type,
    handler: @Sendable @escaping (Input, Metadata) throws -> Output
  ) {
    router.registerHandler(
      forMethod: method, deserializer: ProtobufDeserializer<Input>(),
      serializer: ProtobufSerializer<Output>()
    ) { stream, _ in
      let request = try await ServerRequest(stream: stream)
      return StreamingServerResponse(
        single: ServerResponse(message: try handler(request.message, stream.metadata)))
    }
  }

  private static func account(email: String) -> Chapchoo_Accounts_User {
    var user = Chapchoo_Accounts_User()
    user.id = email == Self.email ? "fixture-owner" : "fixture-other"
    user.email = email
    return user
  }

  private static var agentRecord: Chapchoo_Computers_Agent {
    fixtureAgent(id: "fixture-agent", name: Self.agent, mascot: "01-retriever")
  }

  private static var otherAgentRecord: Chapchoo_Computers_Agent {
    fixtureAgent(id: "fixture-corgi", name: Self.otherAgent, mascot: "03-corgi")
  }

  private static func fixtureAgent(
    id: String, name: String, mascot: String
  ) -> Chapchoo_Computers_Agent {
    var agent = Chapchoo_Computers_Agent()
    agent.id = id
    agent.name = name
    agent.handle = id
    agent.profileImageAssetKey = mascot
    agent.teamID = "fixture-workspace"
    agent.computer.kind = .local
    agent.computer.connector = .disconnected
    return agent
  }

  private static var unauthenticated: RPCError {
    RPCError(
      code: .unauthenticated, message: "Authentication required",
      metadata: ["chapchoo-domain-reason": "DOMAIN_REASON_INVALID_SESSION"])
  }

  private static func validateHistorySource(_ source: Chapchoo_Conversations_RecordSource) throws {
    guard source.agentID == "fixture-agent", source.conversationID == "fixture-conversation",
      source.snapshotID == "fixture-snapshot"
    else { throw RPCError(code: .permissionDenied, message: "Wrong history scope") }
  }

  private static func historyRecord(
    _ kind: Chapchoo_Conversations_RecordKind, nativeID: String, ordinal: Int64
  ) -> Chapchoo_Conversations_RecordMetadata {
    var entry = Chapchoo_Conversations_RecordMetadata()
    entry.kind = kind
    entry.nativeID = nativeID
    entry.anchor.ordinal = ordinal
    entry.updatedOrdinal = ordinal
    return entry
  }

  private static func historyFields(
    _ nativeID: String
  ) -> [(Chapchoo_Conversations_RecordField, Data)] {
    switch nativeID {
    case "user":
      return [(.content, Data("{\"type\":\"text\",\"text\":\"\(historyMessage)\"}\n".utf8))]
    case "tool":
      return [
        (.kind, Data("\"execute\"\n".utf8)),
        (.status, Data("\"completed\"\n".utf8)),
        (.toolInput, Data("{\"command\":\"\(historyCommand)\"}\n".utf8)),
        (.toolOutput, Data("{\"output\":\"/fixture/workspace\"}\n".utf8)),
      ]
    default:
      return []
    }
  }

  private static func validateComputerPage(_ page: Chapchoo_Computers_Page) throws {
    guard page.limit <= 20 else {
      throw RPCError(code: .invalidArgument, message: "Invalid Computer catalog page size")
    }
  }

  private static func token(for email: String) -> String {
    email == Self.email ? "ui-fixture-session" : "ui-fixture-alternate-session"
  }

  private static func authorize(_ metadata: Metadata) throws -> String {
    let values = metadata[stringValues: "authorization"]
    guard
      let email = [Self.email, otherEmail].first(where: {
        values.contains("Bearer \(token(for: $0))")
      })
    else { throw unauthenticated }
    return email
  }
}

final class ConnectedChatTests: XCTestCase {
  @MainActor
  func testAuthorizedChatRestoresAfterRelaunchAndDisablesOfflineSend() async throws {
    let app = XCUIApplication()
    app.launchArguments += ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
    let availability = ActivityAvailability()
    var closed = false
    func closeJourney() {
      guard !closed else { return }
      closed = true
      app.terminate()
      let observers = availability.observers.withLock { Array($0.values) }
      for observer in observers { observer.finish() }
    }
    defer { closeJourney() }
    // On a fresh simulator UIKit can flood XCTest's console while the first
    // keyboard is acquiring focus. Limit this to the initial app process.
    let originalEnvironment = app.launchEnvironment
    app.launchEnvironment["OS_ACTIVITY_MODE"] = "disable"
    app.launch()
    app.launchEnvironment = originalEnvironment
    let address = app.textFields["server-address"]
    guard Self.focusServerAddress(address, in: app) else { return }

    try await withGRPCServer(
      transport: .http2NIOTS(
        address: .ipv4(host: "127.0.0.1", port: 0), transportSecurity: .plaintext),
      services: [ConnectedChatFixture(availability: availability)]
    ) { server in
      defer { closeJourney() }
      let listener = try await server.listeningAddress
      let port = try XCTUnwrap(listener?.ipv4?.port)
      guard Self.exerciseChat(app, address: address, port: port, availability: availability) else {
        return
      }

      // Wide simulator runs set TEST_RUNNER_CHAPCHOO_TEST_REGULAR_NAVIGATION=1.
      if ProcessInfo.processInfo.environment["CHAPCHOO_TEST_REGULAR_NAVIGATION"] == "1" {
        Self.exerciseSplitNavigation(app)
      } else {
        // Only the compact drawer journey needs a second server.
        try await withGRPCServer(
          transport: .http2NIOTS(
            address: .ipv4(host: "127.0.0.1", port: 0), transportSecurity: .plaintext),
          services: [ConnectedChatFixture(availability: availability, fingerprint: 23)]
        ) { studio in
          // Finish streams before either server begins graceful shutdown.
          defer { closeJourney() }
          let studioAddress = try await studio.listeningAddress
          let studioPort = try XCTUnwrap(studioAddress?.ipv4?.port)
          Self.exerciseDrawer(app, studioPort: studioPort, availability: availability)
        }
      }
    }
  }

  @MainActor
  private static func capture(_ name: String, in app: XCUIApplication) {
    XCTContext.runActivity(named: name) { activity in
      let screenshot = XCTAttachment(screenshot: app.screenshot())
      screenshot.name = name
      screenshot.lifetime = .keepAlways
      activity.add(screenshot)
    }
  }

  @MainActor
  private static func focusServerAddress(_ address: XCUIElement, in app: XCUIApplication) -> Bool {
    guard address.wait(for: \.isHittable, toEqual: true, timeout: 10) else {
      XCTFail("The server address field did not become interactive.")
      return false
    }
    address.tap()
    guard app.keyboards.firstMatch.waitForExistence(timeout: 10) else {
      capture("Server address after failed keyboard presentation", in: app)
      XCTFail("The first tap on the server address field did not open the keyboard.")
      return false
    }
    return true
  }

  @MainActor
  private static func verifyServer(
    _ serverURL: String, address: XCUIElement, in app: XCUIApplication
  ) -> Bool {
    address.typeText(serverURL)
    // The first accessibility snapshot can still contain a prefix of the typed URL.
    let typedAddress = app.textFields.matching(identifier: "server-address")
      .matching(NSPredicate(format: "value == %@", serverURL)).firstMatch
    guard typedAddress.isPresent(timeout: 10) else {
      XCTFail("The address field did not contain the complete server URL.")
      return false
    }
    app.buttons["Verify Server"].tap()
    return true
  }

  @MainActor
  private static func exerciseChat(
    _ app: XCUIApplication, address: XCUIElement, port: Int, availability: ActivityAvailability
  ) -> Bool {
    guard verifyServer("http://127.0.0.1:\(port)", address: address, in: app) else { return false }
    let email = app.textFields["Email"]
    guard email.wait(for: \.isHittable, toEqual: true, timeout: 20) else {
      XCTFail("The verified server did not reach the email field.")
      return false
    }
    email.tap()
    guard app.keyboards.firstMatch.isPresent(timeout: 10) else {
      XCTFail("The sign-in form did not open the keyboard.")
      return false
    }
    email.typeText(ConnectedChatFixture.email)
    XCTAssertEqual(email.value as? String, ConnectedChatFixture.email)
    email.typeText("\n")
    let password = app.secureTextFields["Password"]
    password.typeText("synthetic-test")
    app.buttons["Sign In"].tap()

    let agent = app.buttons["home-agent-fixture-agent"]
    guard agent.isPresent(timeout: 20) else {
      XCTFail("The verified workspace did not list the fixture Agent.")
      return false
    }
    app.buttons["New Agent"].tap()
    XCTAssertTrue(app.buttons["Fixture Cloud"].isPresent(timeout: 15))
    app.buttons["Continue"].tap()
    XCTAssertTrue(app.buttons["Fixture Connection"].isPresent(timeout: 15))
    app.buttons["Fixture Connection"].tap()
    app.buttons["Continue"].tap()
    XCTAssertTrue(app.buttons["Create Agent"].isPresent(timeout: 10))
    app.buttons["close-agent-creation"].tap()
    agent.tap()
    let body = app.staticTexts[ConnectedChatFixture.body]
    XCTAssertTrue(body.isPresent(timeout: 20))
    let status = app.buttons["chat-profile-status"]
    XCTAssertTrue(status.isPresent(timeout: 10))
    status.tap()
    XCTAssertTrue(app.navigationBars["Work Status"].isPresent(timeout: 10))
    Self.capture("Work Status", in: app)
    app.buttons["Full History"].tap()
    XCTAssertTrue(app.navigationBars["Full History"].isPresent(timeout: 10))
    let toolRecord = app.buttons.containing(
      NSPredicate(format: "label CONTAINS %@", ConnectedChatFixture.historyCommand)
    ).firstMatch
    XCTAssertTrue(toolRecord.isPresent(timeout: 10))
    XCTAssertTrue(
      app.buttons.containing(
        NSPredicate(format: "label CONTAINS %@", ConnectedChatFixture.historyMessage)
      ).firstMatch.isPresent(timeout: 10))
    Self.capture("Full History", in: app)
    toolRecord.tap()
    XCTAssertTrue(app.staticTexts["Tool Output"].isPresent(timeout: 10))
    XCTAssertTrue(app.navigationBars["Full History"].exists)
    Self.capture("Expanded Full History", in: app)
    toolRecord.tap()
    XCTAssertTrue(app.staticTexts["Tool Output"].waitForNonExistence(timeout: 10))
    app.buttons["BackButton"].tap()
    XCTAssertTrue(app.navigationBars["Work Status"].isPresent(timeout: 10))
    let profile = app.buttons["work-agent-details"]
    XCTAssertTrue(profile.wait(for: \.isHittable, toEqual: true, timeout: 10))
    profile.tap()
    XCTAssertTrue(app.navigationBars["Agent Details"].isPresent(timeout: 10))
    XCTAssertTrue(app.buttons["Edit Profile"].isHittable)
    Self.capture("Agent Details", in: app)
    app.buttons["agent-github-tools"].tap()
    let token = app.secureTextFields["github-token"]
    XCTAssertTrue(token.wait(for: \.isHittable, toEqual: true, timeout: 10))
    XCTAssertEqual(token.label, "Personal access token")
    Self.capture("GitHub token entry", in: app)
    app.buttons["github-close"].tap()
    XCTAssertTrue(app.navigationBars["Agent Details"].isPresent(timeout: 10))
    let prompt = app.buttons["agent-system-prompt"]
    prompt.tap()
    let instructions = app.textViews["system-prompt-instructions"]
    XCTAssertTrue(instructions.isPresent(timeout: 10))
    instructions.tap()
    let savedPrompt = "Use short answers."
    instructions.typeText(savedPrompt)
    app.staticTexts["Instructions"].tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5))
    XCTAssertEqual(instructions.value as? String, savedPrompt)
    instructions.tap()
    app.buttons["Save"].tap()
    XCTAssertTrue(prompt.wait(for: \.isHittable, toEqual: true, timeout: 10))
    XCTAssertEqual(availability.systemPrompt.withLock { $0 }, savedPrompt)
    prompt.tap()
    XCTAssertTrue(instructions.isPresent(timeout: 10))
    XCTAssertEqual(instructions.value as? String, savedPrompt)
    app.buttons["Close"].tap()
    XCTAssertTrue(
      app.buttons["agent-details-done"].wait(for: \.isHittable, toEqual: true, timeout: 10))
    app.buttons["agent-details-done"].tap()
    XCTAssertTrue(app.navigationBars["Work Status"].isPresent(timeout: 10))
    app.buttons["work-status-done"].tap()
    XCTAssertTrue(status.isPresent(timeout: 10))
    XCTAssertTrue(status.label.contains("Mac is offline"))
    XCTAssertFalse(app.buttons["Send"].isEnabled)
    let sendFrame = app.buttons["Send"].frame
    let portrait = app.buttons["Activity: " + ConnectedChatFixture.agent]
    XCTAssertEqual(portrait.frame.midX, status.frame.midX, accuracy: 1)
    XCTAssertLessThanOrEqual(portrait.frame.maxY, status.frame.minY + 2)

    availability.unavailable.withLock { $0 = true }
    availability.changed()
    let failure = app.buttons.matching(
      NSPredicate(
        format: "identifier == %@ AND label CONTAINS %@", "chat-profile-status",
        "Could not refresh work status.")
    ).firstMatch
    XCTAssertTrue(failure.isPresent(timeout: 10))
    XCTAssertTrue(body.exists)
    XCTAssertEqual(app.buttons["Send"].frame, sendFrame)
    let warnings = app.staticTexts.matching(identifier: "Could not refresh work status.")
    XCTAssertEqual(warnings.count, 1)
    // Accessibility publishes the label before the status pill finishes resizing.
    XCTAssertTrue(app.wait(for: \.workWarningFits, toEqual: true, timeout: 5))
    Self.capture("Chat during status recovery", in: app)
    XCTAssertFalse(app.staticTexts["The server is disconnected."].exists)
    XCTAssertFalse(app.staticTexts["This Computer is offline."].exists)
    XCTAssertFalse(app.buttons["Reconnect"].exists)

    // A successful retry must not require a second change on the healthy stream.
    // Work status must recover even while the notification endpoint remains unavailable.
    XCTAssertGreaterThan(availability.notificationAttempts.withLock { $0 }, 0)
    availability.unavailable.withLock { $0 = false }
    XCTAssertTrue(failure.waitForNonExistence(timeout: 10))
    XCTAssertTrue(body.exists)
    XCTAssertEqual(app.buttons["Send"].frame, sendFrame)
    availability.notificationsUnavailable.withLock { $0 = false }

    app.terminate()
    availability.voiceReady.withLock { $0 = true }
    app.launch()
    XCTAssertTrue(body.isPresent(timeout: 20))
    XCTAssertFalse(app.staticTexts["conversation-loading"].exists)

    capture("Restored Chapchoo conversation", in: app)
    let voice = app.buttons["voice-start"]
    XCTAssertTrue(voice.isPresent(timeout: 10))
    let voiceFrame = voice.frame
    voice.tap()
    let close = app.buttons["voice-feedback-close"]
    XCTAssertTrue(close.isPresent(timeout: 10))
    XCTAssertEqual(voice.frame, voiceFrame)
    XCTAssertLessThan(close.frame.maxY, voice.frame.minY)
    capture("Voice feedback", in: app)
    let retry = app.buttons["voice-retry"]
    if app.frame.width <= 600 { XCTAssertFalse(retry.exists) }
    if retry.exists {
      retry.tap()
    } else {
      voice.tap()
    }
    XCTAssertTrue(close.isPresent(timeout: 10))
    XCTAssertEqual(availability.attempts.withLock { $0 }, 2)
    close.tap()
    XCTAssertTrue(close.waitForNonExistence(timeout: 5))
    XCTAssertEqual(voice.frame, voiceFrame)
    exercisePhotoPicker(app)
    exerciseAttachmentList(app)
    exerciseWork(app, availability: availability, voice: voice)
    exerciseTranscript(app, availability: availability)
    return true
  }

  @MainActor
  private static func exerciseAttachmentList(_ app: XCUIApplication) {
    let more = app.buttons["+1 more"]
    XCTAssertTrue(more.wait(for: \.isHittable, toEqual: true, timeout: 10))
    more.tap()
    let title = app.navigationBars["Attachments"]
    XCTAssertTrue(title.isPresent(timeout: 10))
    let third = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "data.csv"))
      .firstMatch
    XCTAssertTrue(third.wait(for: \.isHittable, toEqual: true, timeout: 10))
    capture("Attachment list", in: app)
    title.buttons["Close"].tap()
    XCTAssertTrue(title.waitForNonExistence(timeout: 10))
  }

  @MainActor
  private static func exercisePhotoPicker(_ app: XCUIApplication) {
    let attach = app.buttons["Attach"]
    XCTAssertTrue(attach.wait(for: \.isHittable, toEqual: true, timeout: 10))
    attach.tap()
    app.buttons["Choose Photo"].tap()
    let cancel = app.buttons["Cancel"]
    guard cancel.wait(for: \.isHittable, toEqual: true, timeout: 10) else {
      XCTFail("Choose Photo did not open the photo picker.")
      return
    }
    cancel.tap()
    XCTAssertTrue(attach.wait(for: \.isHittable, toEqual: true, timeout: 10))
  }

  @MainActor
  private static func exerciseWork(
    _ app: XCUIApplication, availability: ActivityAvailability, voice: XCUIElement
  ) {
    let frame = voice.frame
    let summary = app.buttons["current-work"]
    XCTAssertFalse(summary.exists)
    availability.work.withLock {
      $0 = .with {
        $0.id = "work"
        $0.title = "Review files"
        $0.tasks = [
          .with {
            $0.text = "Read files"
            $0.status = .completed
          },
          .with {
            $0.text = "Compare revisions"
            $0.status = .inProgress
          },
        ]
      }
    }
    availability.changed()
    XCTAssertTrue(summary.waitForExistence(timeout: 10))
    XCTAssertTrue(summary.label.contains("1/2"))
    let message = app.staticTexts[ConnectedChatFixture.body]
    let collapsedTop = summary.frame.minY
    let gap = collapsedTop - message.frame.maxY
    summary.tap()
    let step = app.staticTexts["Compare revisions"]
    XCTAssertTrue(step.waitForExistence(timeout: 5))
    XCTAssertEqual(voice.frame, frame)
    XCTAssertLessThan(summary.frame.minY, collapsedTop)
    XCTAssertEqual(summary.frame.minY - message.frame.maxY, gap, accuracy: 2)
    capture("Expanded work", in: app)
    summary.tap()
    XCTAssertTrue(step.waitForNonExistence(timeout: 5))
    XCTAssertEqual(summary.frame.minY, collapsedTop, accuracy: 1)
    XCTAssertEqual(summary.frame.minY - message.frame.maxY, gap, accuracy: 2)
    XCTAssertEqual(voice.frame, frame)
    summary.tap()
    XCTAssertTrue(step.waitForExistence(timeout: 5))
    availability.work.withLock { $0?.tasks[1].status = .completed }
    availability.changed()
    XCTAssertTrue(
      summary.wait(for: \.label, toEqual: "Current work, Review files, 2/2", timeout: 10))
    XCTAssertTrue(step.exists)
    availability.work.withLock { $0 = nil }
    availability.changed()
    XCTAssertTrue(summary.waitForNonExistence(timeout: 10))
    XCTAssertEqual(voice.frame, frame)
  }

  @MainActor
  private static func exerciseTranscript(_ app: XCUIApplication, availability: ActivityAvailability)
  {
    let transcript = app.scrollViews["chat-transcript"]
    let composer = app.textViews["message-composer"]
    XCTAssertTrue(
      app.staticTexts["Past message 30"].wait(for: \.isHittable, toEqual: true, timeout: 10))
    let initialReads = availability.historyReads.withLock { $0 }
    XCTAssertGreaterThanOrEqual(initialReads, 2)
    let leading = app.staticTexts[ConnectedChatFixture.body].frame.minX
    XCTAssertGreaterThan(leading, transcript.frame.minX)
    let jump = app.buttons["View new messages"]
    availability.replies.withLock { $0 = (1...20).map { "Earlier reply \($0)" } }
    availability.changed()
    XCTAssertTrue(
      app.staticTexts["Earlier reply 20"].wait(for: \.isHittable, toEqual: true, timeout: 10))

    availability.replies.withLock {
      $0.append("## Overview\n\n> Quoted reply\n\nArrived at the bottom")
    }
    availability.changed()
    let latest = app.staticTexts["Arrived at the bottom"]
    XCTAssertTrue(latest.wait(for: \.isHittable, toEqual: true, timeout: 10))
    XCTAssertLessThan(transcript.frame.minY, app.buttons["Open Navigation"].frame.midY)
    XCTAssertGreaterThan(transcript.frame.maxY, composer.frame.midY)
    XCTAssertLessThanOrEqual(latest.frame.maxY, composer.frame.minY)
    XCTAssertEqual(latest.frame.minX, leading, accuracy: 1)
    let quote = app.staticTexts["Quoted reply"]
    XCTAssertTrue(quote.exists)
    XCTAssertGreaterThan(quote.frame.minX, leading)
    XCTAssertTrue(app.staticTexts["Overview"].exists)
    XCTAssertFalse(jump.exists)
    capture("Following replies", in: app)

    transcript.swipeUp()
    let down = app.buttons["Scroll down"]
    XCTAssertFalse(down.exists)
    XCTAssertEqual(availability.historyReads.withLock { $0 }, initialReads)
    transcript.swipeDown()
    XCTAssertTrue(down.waitForExistence(timeout: 5))
    XCTAssertEqual(down.frame.midX, transcript.frame.midX, accuracy: 1)
    capture("Return to latest", in: app)
    let first = app.staticTexts["Past message 11"]
    for _ in 0..<8 where availability.historyReads.withLock({ $0 }) == initialReads {
      transcript.swipeDown()
    }
    XCTAssertEqual(availability.historyReads.withLock { $0 }, initialReads + 1)
    // The fixture counts requests before SwiftUI inserts the page and restores its anchor.
    guard first.wait(for: \.isHittable, toEqual: true, timeout: 5) else {
      capture("History anchor missing", in: app)
      XCTFail("The former first message left the viewport during pagination.")
      return
    }
    let older = app.staticTexts["Past message 10"]
    transcript.swipeDown()
    XCTAssertTrue(older.wait(for: \.isHittable, toEqual: true, timeout: 5))
    availability.replies.withLock { $0.append("Arrived while reading") }
    availability.changed()
    guard jump.waitForExistence(timeout: 10) else {
      XCTFail("Expected a new message action while browsing earlier replies.")
      return
    }
    let unseen = app.staticTexts["Arrived while reading"]
    XCTAssertFalse(unseen.exists && unseen.isHittable)
    capture("Reading earlier replies", in: app)
    jump.tap()
    guard unseen.wait(for: \.isHittable, toEqual: true, timeout: 10) else {
      capture("Jump missed the latest reply", in: app)
      XCTFail("The jump stopped before the reply received while reading history.")
      return
    }
    XCTAssertTrue(jump.waitForNonExistence(timeout: 5))
    XCTAssertLessThanOrEqual(unseen.frame.maxY, composer.frame.minY)
    XCTAssertEqual(unseen.frame.minX, leading, accuracy: 1)

    let reply = (1...85).map { "Line \($0) with text behind the floating controls" }.joined(
      separator: "\n")
    availability.replies.withLock { $0.append(reply) }
    availability.changed()
    let longReply = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", "Line 1"))
      .firstMatch
    XCTAssertTrue(longReply.wait(for: \.isHittable, toEqual: true, timeout: 10))
    let gap = composer.frame.minY - longReply.frame.maxY
    XCTAssertGreaterThanOrEqual(gap, -1)
    XCTAssertFalse(jump.exists)
    capture("End of a long reply", in: app)

    composer.tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
    XCTAssertTrue(longReply.isHittable)
    XCTAssertEqual(composer.frame.minY - longReply.frame.maxY, gap, accuracy: 2)
    XCTAssertFalse(down.exists)
    capture("Focused composer after a long reply", in: app)
    composer.typeText("Hi")
    app.buttons["Send"].tap()
    let sender = transcript.staticTexts["You"]
    XCTAssertTrue(sender.wait(for: \.isHittable, toEqual: true, timeout: 10))
    XCTAssertEqual(longReply.frame.minX, leading, accuracy: 1)
    XCTAssertEqual(sender.frame.maxX, 2 * transcript.frame.midX - leading, accuracy: 1)
    capture("Queued message after a long reply", in: app)
    let submission = XCTNSPredicateExpectation(
      predicate: NSPredicate { _, _ in availability.submittedID.withLock { $0 != nil } },
      object: nil)
    guard XCTWaiter.wait(for: [submission], timeout: 10) == .completed else {
      XCTFail("The server never received the queued input.")
      return
    }
    availability.replies.withLock { $0.append(contentsOf: ["Hi", "Confirmed reply"]) }
    availability.changed()
    let confirmed = transcript.staticTexts["Confirmed reply"]
    XCTAssertTrue(confirmed.wait(for: \.isHittable, toEqual: true, timeout: 10))
    XCTAssertEqual(transcript.staticTexts.matching(identifier: "Hi").count, 1)
    XCTAssertTrue(sender.exists)
    XCTAssertGreaterThan(transcript.staticTexts["Hi"].frame.midX, transcript.frame.midX)
    let confirmedGap = composer.frame.minY - confirmed.frame.maxY
    XCTAssertGreaterThanOrEqual(confirmedGap, -1)
    XCTAssertFalse(down.exists)
    XCTAssertTrue(app.keyboards.firstMatch.exists)
    capture("Confirmed reply with keyboard", in: app)
    confirmed.tap()
    XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5))
    XCTAssertTrue(confirmed.isHittable)
    XCTAssertEqual(composer.frame.minY - confirmed.frame.maxY, confirmedGap, accuracy: 2)
    capture("Confirmed reply after keyboard dismissal", in: app)
    XCTAssertFalse(down.exists)
  }

  @MainActor
  private static func exerciseSplitNavigation(_ app: XCUIApplication) {
    let home = app.buttons["Home"]
    guard home.isPresent(timeout: 10) else {
      XCTFail("Expected the navigation drawer or the system sidebar.")
      return
    }
    let corgi = app.buttons.matching(
      NSPredicate(format: "label BEGINSWITH %@", ConnectedChatFixture.otherAgent)
    ).firstMatch
    XCTAssertTrue(corgi.exists)
    corgi.tap()
    let corgiPresence = app.buttons.matching(
      NSPredicate(
        format: "identifier == %@ AND label CONTAINS %@",
        "chat-profile-status", ConnectedChatFixture.otherAgent)
    ).firstMatch
    XCTAssertTrue(corgiPresence.isPresent(timeout: 10))
    XCTAssertTrue(app.buttons["Servers"].exists)
    XCTAssertTrue(app.buttons["Workspace"].exists)
    capture("System sidebar with Agent Chat", in: app)
    home.tap()
    XCTAssertTrue(app.buttons["New Agent"].isPresent(timeout: 10))
    capture("System sidebar with Home", in: app)
  }

  @MainActor
  private static func exerciseDrawer(
    _ app: XCUIApplication, studioPort: Int, availability: ActivityAvailability
  ) {
    let open = app.buttons["Open Navigation"]
    let chooser = app.buttons["Switch Connection"]
    let home = app.buttons["Home"]
    let corgi = app.buttons.matching(
      NSPredicate(format: "label BEGINSWITH %@", ConnectedChatFixture.otherAgent)
    ).firstMatch
    let close = app.buttons["Close Navigation"]
    let addServer = app.buttons["Add Server"]

    guard open.isPresent(timeout: 10) else {
      XCTFail("The iPhone Chat did not expose the navigation drawer.")
      return
    }
    let edge = app.coordinate(withNormalizedOffset: CGVector(dx: 0.015, dy: 0.45))
    let inside = app.coordinate(withNormalizedOffset: CGVector(dx: 0.65, dy: 0.45))
    edge.press(forDuration: 0.05, thenDragTo: inside)
    XCTAssertTrue(home.isPresent(timeout: 10))
    XCTAssertTrue(corgi.exists)
    capture("Navigation drawer", in: app)
    corgi.tap()
    let corgiPresence = app.buttons.matching(
      NSPredicate(
        format: "identifier == %@ AND label CONTAINS %@",
        "chat-profile-status", ConnectedChatFixture.otherAgent)
    ).firstMatch
    XCTAssertTrue(corgiPresence.isPresent(timeout: 10))
    let marker = app.staticTexts["Read up to here"]
    XCTAssertTrue(marker.wait(for: \.isHittable, toEqual: true, timeout: 10))
    XCTAssertEqual(marker.frame.midX, app.scrollViews["chat-transcript"].frame.midX, accuracy: 1)
    let prior = app.staticTexts["Past message 30"]
    XCTAssertTrue(prior.wait(for: \.isHittable, toEqual: true, timeout: 10))
    XCTAssertLessThan(prior.frame.maxY, marker.frame.minY)
    XCTAssertTrue(marker.isHittable)
    capture("Unread boundary", in: app)
    open.tap()
    home.tap()
    // The Home hierarchy exists while the previous drawer is still leaving the hit-test area.
    guard app.buttons["New Agent"].wait(for: \.isHittable, toEqual: true, timeout: 10),
      open.isHittable, !close.exists
    else {
      XCTFail("Home did not regain navigation after leaving chat.")
      return
    }
    edge.press(forDuration: 0.05, thenDragTo: inside)
    guard chooser.wait(for: \.isHittable, toEqual: true, timeout: 5) else {
      capture("Home edge swipe failed", in: app)
      XCTFail("The Home edge swipe did not expose the connection switcher.")
      return
    }
    chooser.tap()
    XCTAssertTrue(addServer.isPresent(timeout: 10))
    let addAccount = app.buttons["Add Account to 127.0.0.1"]
    addAccount.tap()
    XCTAssertTrue(app.staticTexts["Sign In"].isPresent(timeout: 10))
    availability.reauthenticate.withLock { $0 = ConnectedChatFixture.email }
    app.buttons["Cancel"].tap()
    signIn(app, emailAddress: ConnectedChatFixture.email, reauthenticating: true)
    XCTAssertTrue(addAccount.isPresent(timeout: 10))
    addAccount.tap()
    signIn(app, emailAddress: ConnectedChatFixture.otherEmail)
    XCTAssertTrue(app.buttons[ConnectedChatFixture.alternateAgent].isPresent(timeout: 10))
    open.tap()
    chooser.tap()
    XCTAssertTrue(addServer.isPresent(timeout: 10))
    addServer.tap()
    let address = app.textFields["server-address"]
    XCTAssertTrue(address.isPresent(timeout: 10))
    app.buttons["Cancel"].tap()
    XCTAssertTrue(addServer.isPresent(timeout: 10))
    addServer.tap()
    guard focusServerAddress(address, in: app),
      verifyServer("http://localhost:\(studioPort)", address: address, in: app)
    else { return }
    signIn(app, emailAddress: ConnectedChatFixture.email)
    XCTAssertTrue(corgi.isPresent(timeout: 10))

    open.tap()
    chooser.tap()
    let original = app.buttons["\(ConnectedChatFixture.email), 127.0.0.1"]
    let alternate = app.buttons["\(ConnectedChatFixture.otherEmail), 127.0.0.1"]
    let secondServer = app.buttons["\(ConnectedChatFixture.email), localhost"]
    XCTAssertTrue(secondServer.isPresent(timeout: 10))
    XCTAssertTrue(secondServer.isSelected)
    XCTAssertFalse(original.isSelected)
    capture("Server and account selector", in: app)
    original.tap()
    XCTAssertTrue(chooser.isPresent(timeout: 10))
    XCTAssertTrue(app.buttons[ConnectedChatFixture.agent].isPresent(timeout: 10))
    XCTAssertFalse(app.buttons[ConnectedChatFixture.alternateAgent].exists)
    chooser.tap()
    XCTAssertTrue(original.isPresent(timeout: 10))
    XCTAssertTrue(original.isSelected)
    XCTAssertFalse(secondServer.isSelected)
    availability.reauthenticate.withLock { $0 = ConnectedChatFixture.otherEmail }
    alternate.tap()
    signIn(app, emailAddress: ConnectedChatFixture.otherEmail, reauthenticating: true)
    XCTAssertTrue(chooser.isPresent(timeout: 10))
    XCTAssertTrue(app.buttons[ConnectedChatFixture.alternateAgent].isPresent(timeout: 10))
    XCTAssertFalse(corgi.exists)
    capture("After switching accounts", in: app)
    close.tap()
    XCTAssertTrue(app.buttons["New Agent"].isPresent(timeout: 10))
    open.tap()
    chooser.tap()
    app.buttons["Manage Servers"].tap()
    XCTAssertTrue(app.navigationBars["Servers"].isPresent(timeout: 10))
    XCTAssertTrue(app.buttons["Manage"].firstMatch.exists)
  }

  @MainActor
  private static func signIn(
    _ app: XCUIApplication, emailAddress: String, reauthenticating: Bool = false
  ) {
    let fields = app.textFields.matching(identifier: "Email")
    let email =
      reauthenticating
      ? fields.matching(NSPredicate(format: "enabled == false AND value == %@", emailAddress))
        .firstMatch
      : fields.firstMatch
    guard email.isPresent(timeout: 20) else {
      XCTFail("The connection did not reach sign-in.")
      return
    }
    if !reauthenticating {
      email.tap()
      email.typeText(emailAddress)
      email.typeText("\n")
    }
    let password = app.secureTextFields["Password"]
    XCTAssertTrue(password.wait(for: \.isHittable, toEqual: true, timeout: 10))
    password.tap()
    password.typeText("synthetic-test")
    app.buttons["Sign In"].tap()
  }

}

@MainActor
extension XCUIElement {
  // XCTest delays the first wait poll even after a tap has settled. Check the
  // current screen first, retaining the full wait for asynchronous arrivals.
  fileprivate func isPresent(timeout: TimeInterval) -> Bool {
    exists || waitForExistence(timeout: timeout)
  }

  fileprivate var workWarningFits: Bool {
    let warning = staticTexts["Could not refresh work status."]
    let pill = buttons["chat-profile-status"]
    return warning.exists && pill.exists && pill.frame.contains(warning.frame)
  }
}
