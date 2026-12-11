import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2TransportServices
import GRPCProtobuf
import SwiftProtobuf
import Synchronization
import XCTest

private final class ActivityAvailability: Sendable {
  let unavailable = Mutex(false)
}

private struct ConnectedChatFixture: RegistrableRPCService {
  static let agent = "Fixture Agent"
  static let body = "The full message includes its final sentence."
  static let email = "native-fixture@example.invalid"
  let availability: ActivityAvailability

  func registerMethods<Transport: GRPCCore.ServerTransport>(with router: inout RPCRouter<Transport>)
  {
    typealias Empty = Google_Protobuf_Empty
    typealias Accounts = Chapchoo_Accounts_Authentication.Method
    typealias Agents = Chapchoo_Computers_Agents.Method
    typealias Chat = Chapchoo_Conversations_Conversations.Method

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
      result.fingerprint = Data(repeating: 19, count: 16)
      return result
    }
    Self.unary(
      &router, Accounts.PasswordLogin.descriptor, Chapchoo_Accounts_PasswordLoginRequest.self,
      requiresSession: false
    ) { request in
      guard request.email == Self.email, request.password == "synthetic-test" else {
        throw Self.unauthenticated
      }
      var result = Chapchoo_Accounts_AuthSession()
      result.user = Self.account
      result.token = "ui-fixture-session"
      result.expiresAt = Google_Protobuf_Timestamp(date: Date().addingTimeInterval(3600))
      return result
    }
    Self.unary(&router, Accounts.Identity.descriptor, Empty.self) { _ in Self.account }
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
    Self.unary(&router, Agents.List.descriptor, Chapchoo_Computers_AgentListRequest.self) { input in
      try Self.validateComputerPage(input.page)
      guard input.teamID == "fixture-workspace" else {
        throw RPCError(code: .permissionDenied, message: "Wrong workspace")
      }
      var response = Chapchoo_Computers_AgentList()
      response.items = [Self.agentRecord]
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
      guard input.agentID == "fixture-agent" else {
        throw RPCError(code: .notFound, message: "Unknown Agent")
      }
      return Self.agentRecord
    }
    Self.unary(
      &router, Chat.Current.descriptor, Chapchoo_Conversations_OwnerConversationRequest.self
    ) {
      _ in
      var value = Chapchoo_Conversations_OwnerConversation()
      value.conversation.conversationID = "fixture-conversation"
      return value
    }
    Self.unary(&router, Chat.Inputs.descriptor, Chapchoo_Conversations_OwnerInputsRequest.self) {
      _ in
      if availability.unavailable.withLock({ $0 }) {
        throw RPCError(code: .unavailable, message: "Fixture activity read unavailable")
      }
      return Chapchoo_Conversations_RetainedInputs()
    }
    router.registerHandler(
      forMethod: Chat.ReadMessagePage.descriptor,
      deserializer: ProtobufDeserializer<Chapchoo_Conversations_OwnerMessagesRequest>(),
      serializer: ProtobufSerializer<Chapchoo_Conversations_MessagePageFrame>()
    ) { stream, _ in
      try Self.authorize(stream.metadata)
      let input = try await ServerRequest(stream: stream).message
      guard input.scope.agentID == "fixture-agent", input.teamID == "fixture-workspace" else {
        throw RPCError(code: .permissionDenied, message: "Wrong transcript scope")
      }
      guard (1...25).contains(input.limit) else {
        throw RPCError(code: .invalidArgument, message: "Invalid transcript page size")
      }
      let messageBody = Data(Self.body.utf8)
      let cacheVerified =
        input.hasCachedHead && input.cachedHead.order == 1
        && input.cachedHead.receiptID == "fixture-message"
      return StreamingServerResponse(metadata: [:]) { writer in
        var header = Chapchoo_Conversations_MessageRegion()
        header.conversationID = "fixture-conversation"
        header.through = 1
        header.cacheVerified = cacheVerified
        if !cacheVerified {
          var message = Chapchoo_Conversations_MessageMetadata()
          message.id = "fixture-message"
          message.receiptOrder = 1
          message.role = .agent
          message.totalBytes = Int64(messageBody.count)
          header.messages = [message]
        }
        var frame = Chapchoo_Conversations_MessagePageFrame()
        frame.region = header
        try await writer.write(frame)
        if !cacheVerified {
          var body = Chapchoo_Conversations_FieldChunk()
          body.totalBytes = Int64(messageBody.count)
          body.content = messageBody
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
    router.registerHandler(
      forMethod: method, deserializer: ProtobufDeserializer<Input>(),
      serializer: ProtobufSerializer<Output>()
    ) { stream, _ in
      if requiresSession { try authorize(stream.metadata) }
      let request = try await ServerRequest(stream: stream)
      return StreamingServerResponse(single: ServerResponse(message: try handler(request.message)))
    }
  }

  private static var account: Chapchoo_Accounts_User {
    var user = Chapchoo_Accounts_User()
    user.id = "fixture-owner"
    user.email = email
    return user
  }

  private static var agentRecord: Chapchoo_Computers_Agent {
    var agent = Chapchoo_Computers_Agent()
    agent.id = "fixture-agent"
    agent.name = Self.agent
    agent.handle = "fixture"
    agent.profileImageAssetKey = "01-retriever"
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

  private static func validateComputerPage(_ page: Chapchoo_Computers_Page) throws {
    guard page.limit <= 20 else {
      throw RPCError(code: .invalidArgument, message: "Invalid Computer catalog page size")
    }
  }

  private static func authorize(_ metadata: Metadata) throws {
    guard metadata[stringValues: "authorization"].contains("Bearer ui-fixture-session") else {
      throw unauthenticated
    }
  }
}

final class ConnectedChatTests: XCTestCase {
  func testAuthorizedChatRestoresAfterRelaunchAndDisablesOfflineSend() async throws {
    let availability = ActivityAvailability()
    try await withGRPCServer(
      transport: .http2NIOTS(
        address: .ipv4(host: "127.0.0.1", port: 0), transportSecurity: .plaintext),
      services: [ConnectedChatFixture(availability: availability)]
    ) { server in
      let listener = try await server.listeningAddress
      let port = try XCTUnwrap(listener?.ipv4?.port)
      try await Self.exerciseChat(port: port, availability: availability)
    }
  }

  @MainActor
  private static func exerciseChat(port: Int, availability: ActivityAvailability) throws {
    let app = XCUIApplication()
    app.launch()
    let address = app.textFields["server-address"]
    guard address.waitForExistence(timeout: 10) else {
      XCTFail("A fresh simulator must open server addition.")
      return
    }
    address.tap()
    address.typeText("http://127.0.0.1:\(port)")
    app.buttons["Verify Server"].tap()
    let email = app.textFields["Email"]
    guard email.wait(for: \.isHittable, toEqual: true, timeout: 20) else {
      XCTFail("The verified server did not reach the email field.")
      return
    }
    email.tap()
    guard app.keyboards.firstMatch.waitForExistence(timeout: 10) else {
      XCTFail("The sign-in form did not open the keyboard.")
      return
    }
    email.typeText(ConnectedChatFixture.email)
    XCTAssertEqual(email.value as? String, ConnectedChatFixture.email)
    email.typeText("\n")
    let password = app.secureTextFields["Password"]
    password.typeText("synthetic-test")
    app.buttons["Sign In"].tap()

    let agent = app.buttons[ConnectedChatFixture.agent]
    guard agent.waitForExistence(timeout: 20) else {
      XCTFail("The verified workspace did not list the fixture Agent.")
      return
    }
    app.buttons["New Agent"].tap()
    XCTAssertTrue(app.buttons["Fixture Cloud"].waitForExistence(timeout: 15))
    app.buttons["Continue"].tap()
    XCTAssertTrue(app.buttons["Fixture Connection"].waitForExistence(timeout: 15))
    app.buttons["Fixture Connection"].tap()
    app.buttons["Continue"].tap()
    XCTAssertTrue(app.buttons["Create Agent"].waitForExistence(timeout: 10))
    app.navigationBars.buttons["Close"].tap()
    agent.tap()
    let body = app.staticTexts[ConnectedChatFixture.body]
    XCTAssertTrue(body.waitForExistence(timeout: 20))
    if app.buttons["Agents and conversations"].exists {
      app.buttons["Agents and conversations"].tap()
      XCTAssertTrue(app.buttons["All Agents"].waitForExistence(timeout: 10))
      app.navigationBars.buttons["Close"].tap()
    }
    let status = app.buttons["chat-profile-status"]
    XCTAssertTrue(status.waitForExistence(timeout: 10))
    status.tap()
    XCTAssertTrue(app.navigationBars["Work Status"].waitForExistence(timeout: 10))
    app.buttons["Done"].tap()
    XCTAssertTrue(app.staticTexts["This Computer is offline."].waitForExistence(timeout: 10))
    XCTAssertFalse(app.buttons["Send"].isEnabled)

    availability.unavailable.withLock { $0 = true }
    let workStatusFailure = app.staticTexts["Could not refresh work status."]
    XCTAssertTrue(workStatusFailure.waitForExistence(timeout: 10))
    XCTAssertTrue(body.exists)
    XCTAssertTrue(app.staticTexts["This Computer is offline."].exists)
    XCTAssertFalse(app.staticTexts["The server is disconnected."].exists)

    availability.unavailable.withLock { $0 = false }
    XCTAssertTrue(workStatusFailure.waitForNonExistence(timeout: 10))
    XCTAssertTrue(body.exists)

    app.terminate()
    app.launch()
    XCTAssertTrue(body.waitForExistence(timeout: 20))
    XCTAssertFalse(app.staticTexts["conversation-loading"].exists)

    let capture = XCTAttachment(screenshot: app.screenshot())
    capture.name = "Restored Chapchoo conversation"
    capture.lifetime = .keepAlways
    XCTContext.runActivity(named: "Restored Agent chat") { $0.add(capture) }

  }
}
