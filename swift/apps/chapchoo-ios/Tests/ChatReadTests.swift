import Foundation
import Testing

@testable import Chapchoo

func messageFrames(for body: String) -> [Chapchoo_Conversations_MessagePageFrame] {
  let bytes = Data(body.utf8)
  var header = Chapchoo_Conversations_MessageRegion()
  header.conversationID = "fixture-conversation"
  header.through = 2
  var message = Chapchoo_Conversations_MessageMetadata()
  message.id = "message-1"
  message.role = .agent
  message.receiptOrder = 1
  message.totalBytes = Int64(bytes.count)
  var upload = Chapchoo_Conversations_MessageAttachment()
  upload.id = "fixture-file"
  upload.displayName = "example.png"
  upload.hasSavedPreview_p = true
  var attachmentOnly = Chapchoo_Conversations_MessageMetadata()
  attachmentOnly.id = "message-2"
  attachmentOnly.role = .user
  attachmentOnly.receiptOrder = 2
  attachmentOnly.attachments = [upload]
  attachmentOnly.sourceInputRequestID = "fixture-input"
  header.messages = [message, attachmentOnly]
  var initial = Chapchoo_Conversations_MessagePageFrame()
  initial.part = .region(header)
  return [initial]
    + stride(from: 0, to: bytes.count, by: 32_768).map { offset in
      var chunk = Chapchoo_Conversations_FieldChunk()
      chunk.content = bytes.subdata(in: offset..<min(offset + 32_768, bytes.count))
      chunk.offset = UInt32(offset)
      chunk.totalBytes = Int64(bytes.count)
      var frame = Chapchoo_Conversations_MessagePageFrame()
      frame.part = .body(chunk)
      return frame
    }
}

@Test func emitsOnlyCompleteOrderedMessageBodies() throws {
  let body = String(repeating: "a", count: 32_767) + "🪁\n" + String(repeating: "글", count: 900)
  let frames = messageFrames(for: body)
  var reader = MessagePageReader()
  for frame in frames.dropLast() { try reader.read(frame) }
  #expect(throws: ClientFailure.self) { try reader.finish() }
  try reader.read(try #require(frames.last))
  let page = try reader.finish()
  #expect(page.messages.map(\.order) == [1, 2])
  #expect(page.messages.first?.body == body)
  #expect(page.messages.last?.body == "")
  #expect(page.messages.last?.attachments.first?.hasPreview == true)
  #expect(page.messages.last?.inputRequestID == "fixture-input")
}

@Test func rejectsUnexpectedBodyOffset() throws {
  let frames = messageFrames(for: "full message")
  var reader = MessagePageReader()
  try reader.read(try #require(frames.first))
  var body = try #require(frames.last)
  body.body.offset = 1
  #expect(throws: ClientFailure.self) { try reader.read(body) }
}

@Test func queuesCloudStartButDisablesAnOfflineMac() throws {
  var wire = Chapchoo_Computers_Agent()
  wire.id = "agent"
  wire.name = "Agent"
  wire.teamID = "workspace"
  wire.computer.kind = .local
  wire.computer.connector = .disconnected
  let local = try AgentRecord(wire, workspaceID: "workspace")
  #expect(!ChatSnapshot(record: local, conversation: .init()).canSend)
  wire.computer.kind = .cloud
  wire.computer.power = .stopped
  let unavailable = try AgentRecord(wire, workspaceID: "workspace")
  #expect(!ChatSnapshot(record: unavailable, conversation: .init()).canSend)
  var start = Chapchoo_Computers_ActionAvailability()
  start.action = .start
  start.available = true
  wire.computer.actions = [start]
  let cloud = try AgentRecord(wire, workspaceID: "workspace")
  let snapshot = ChatSnapshot(record: cloud, conversation: .init())
  #expect(snapshot.canSend)
  #expect(!snapshot.canUpload)
}

@Test(arguments: [Chapchoo_Computers_ComputerKind.local, .cloud])
func usesSameIdleAndWorkLabelsForMacAndCloud(kind: Chapchoo_Computers_ComputerKind) throws {
  var wire = Chapchoo_Computers_Agent()
  wire.id = "agent"
  wire.name = "Agent"
  wire.teamID = "workspace"
  wire.computer.kind = kind
  wire.computer.desired = .running
  wire.computer.power = .running
  wire.computer.phase = .completed
  wire.computer.connector = .connected
  let record = try AgentRecord(wire, workspaceID: "workspace")
  var conversation = Chapchoo_Conversations_OwnerConversation()
  conversation.observedNative.foreground = .idle
  #expect(ChatSnapshot(record: record, conversation: conversation).activityPresentation == .idle)
  conversation.clearObservedNative()
  conversation.conversation.status = .notStarted
  #expect(
    ChatSnapshot(record: record, conversation: conversation).activityPresentation
      == .issue(String(localized: "Codex authentication required")))
  conversation.observedNative.foreground = .running
  conversation.observedNative.workID = "active-work"
  #expect(
    ChatSnapshot(record: record, conversation: conversation).activityPresentation == .refreshing())
  conversation.observedNative.progress.kind = .thinking
  #expect(
    ChatSnapshot(record: record, conversation: conversation).activityPresentation
      == .working(String(localized: "Thinking")))
  conversation.waitingForInput = true
  #expect(
    ChatSnapshot(record: record, conversation: conversation).activityPresentation
      == .status(String(localized: "Waiting for your answer")))
}

@Test func aMultiPageCatchUpContinuesFromTheFetchedReceipt() throws {
  let received = (21...60).map { order in
    ChatMessage(
      id: "message-\(order)", order: Int64(order), fromUser: false, body: "Complete text",
      attachments: [], inputRequestID: nil)
  }
  let response = ChatMessagePage(
    conversationID: "fixture-conversation", head: 109, matchesCache: true, reset: false,
    messages: received)
  let checkpoint = response.checkpoint(retaining: received)
  #expect(checkpoint.head == 60)
  #expect(checkpoint.messages.last?.id == "message-60")
  #expect(response.head == 109)
}

@Test func decodesSupportedInputsAlongsideAnUnknownOptionalFormField() throws {
  let data = Data(
    """
    {
      "mode": "form",
      "sessionId": "fixture-session",
      "message": "Choose a label",
      "requestedSchema": {
        "type": "object",
        "required": ["label"],
        "properties": {
          "label": { "type": "string", "title": "Label" },
          "metadata": { "type": "object", "properties": {} }
        }
      }
    }
    """.utf8)
  let form = try JSONDecoder().decode(LiveChatQuestion.Form.self, from: data)
  #expect(form.requestedSchema.required == ["label"])
  #expect(form.requestedSchema.properties["label"]?.type == .string)
  #expect(form.requestedSchema.properties["metadata"]?.type == .unsupported)
}

@Test func formBoundsCountUnicodeScalarsLikeTheServer() {
  let composed = "e\u{301}"
  #expect(formTextFits(composed, minimum: 2, maximum: 2))
  #expect(!formTextFits(composed, minimum: nil, maximum: 1))
  #expect(formTextFits("🇰🇷", minimum: 2, maximum: nil))
}

@Test func theComposerRequiresAValidMessageEvenWithAttachments() {
  #expect(!PreparedInput.acceptsText(""))
  #expect(!PreparedInput.acceptsText(" \n\t"))
  #expect(!PreparedInput.acceptsText("draft\0"))
  #expect(PreparedInput.acceptsText("  보낼 메시지  "))
}

@Test func modelAndPermissionWritesAdvanceSeparateServerRevisions() throws {
  var live = Chapchoo_Conversations_OwnerConversationModel()
  live.target.conversationID = "conversation"
  var offered = Chapchoo_Conversations_ModelChoice()
  offered.id = "fixture-model"
  live.options.choices = [offered]
  live.savedRequestID = "original-save"
  live.savedTuning.permissionMode = .approveForMe

  let model = ExecutionModelEdit.model(id: offered.id, effort: "high", speed: .fast)
  let request = try model.request(agentID: "agent", current: live, requestID: "model-save")
  #expect(request.modelID == offered.id)
  #expect(!request.tuning.hasPermissionMode)
  #expect(request.expectedRequestID == "original-save")
  var modelReceipt = Chapchoo_Conversations_ModelSaveReceipt()
  modelReceipt.requestID = request.requestID
  modelReceipt.model = offered
  modelReceipt.tuning = request.tuning
  let afterModel = try model.apply(modelReceipt, to: live)
  #expect(afterModel.savedTuning.permissionMode == .approveForMe)

  let permissions = ExecutionModelEdit.permission(.askForApproval)
  let next = try permissions.request(agentID: "agent", current: afterModel, requestID: "mode-save")
  #expect(!next.hasModelID)
  #expect(!next.tuning.hasEffort)
  #expect(!next.tuning.hasSpeed)
  #expect(next.tuning.permissionMode == .askForApproval)
  #expect(next.expectedRequestID == request.requestID)
  var permissionReceipt = Chapchoo_Conversations_ModelSaveReceipt()
  permissionReceipt.requestID = next.requestID
  permissionReceipt.tuning = next.tuning
  let saved = try permissions.apply(permissionReceipt, to: afterModel)
  #expect(saved.current.id == offered.id)
  #expect(saved.savedTuning.effort == "high")
  #expect(saved.savedTuning.speed == .fast)
  #expect(saved.savedRequestID == next.requestID)
}

@Test @MainActor
func changesRequireReadinessAndRejectRetiredOwners() async throws {
  let changes = AccountChanges()
  let first = changes.begin()
  var hint = Chapchoo_Accounts_ClientChange()
  hint.scope = .chat
  hint.agentIds = ["a"]
  #expect(throws: ClientFailure.self) { try changes.receive(hint, attempt: first) }
  let current = changes.begin()
  var ready = Chapchoo_Accounts_ClientChange()
  ready.scope = .ready
  #expect(throws: CancellationError.self) { try changes.receive(ready, attempt: first) }
  try changes.receive(ready, attempt: current)
  changes.end(first)
  #expect(changes.connected)
  #expect(throws: ClientFailure.self) { try changes.receive(ready, attempt: current) }
  #expect(AccountChanges.Target.agent("a").matches(hint))
  #expect(!AccountChanges.Target.agent("b").matches(hint))
  #expect(!AccountChanges.Target.navigation.matches(hint))
  changes.end(current)
  #expect(!changes.connected)
}

@Test func outgoingBodySurvivesAcceptanceAndReorderedReadsUntilRecorded() {
  var state = ChatReadState()
  state.draft = "Hello"
  state.uploads = [
    ChatUpload(
      info: AttachmentInfo(name: "photo.png"),
      phase: .ready(ChatUploadReceipt(id: "upload", conversationID: "chat")))
  ]
  let input = PreparedInput(
    requestID: "send", conversationID: "chat", text: state.draft, uploads: ["upload"])
  state.enqueue(input)
  #expect(state.draft.isEmpty)
  #expect(state.outgoing.first?.text == "Hello")
  #expect(state.outgoing.first?.attachments == ["photo.png"])
  state.draft = "Next"
  var receipt = Chapchoo_Conversations_InputAcceptance()
  receipt.id = "operation"
  receipt.requestID = "send"
  receipt.conversationID = "chat"
  state.accepted(receipt)
  state.reconcile(PendingPage())
  #expect(state.outgoing.count == 1)
  let pending = PendingChatInput(
    text: "Hello", attachments: ["photo.png"], receipt: receipt, failed: false, delivery: nil)
  let page = PendingPage(inputs: [pending])
  state.reconcile(page)
  state.reconcile(PendingPage(closed: ["operation"]))
  #expect(state.outgoing.count == 1)
  state.conversationID = "chat"
  state.messages = [
    ChatMessage(
      id: "receipt", order: 1, fromUser: true, body: "Hello", attachments: [],
      inputRequestID: "send")
  ]
  state.reconcileMessages()
  state.reconcile(page)
  #expect(state.outgoing.isEmpty)
  #expect(state.draft == "Next")
}

@Test func acknowledgedAttemptIsCheckedBeforeItsFirstRetainedPage() throws {
  var state = ChatReadState()
  let draft = PreparedInput(
    requestID: "acknowledged", conversationID: "chat", text: "Pending", uploads: [])
  state.enqueue(draft)
  var acceptance = Chapchoo_Conversations_InputAcceptance()
  acceptance.requestID = draft.requestID
  acceptance.id = "exact-operation"
  acceptance.conversationID = "chat"
  acceptance.target.target = .snapshotID("snapshot")
  acceptance.expiresAt = 300_000
  state.accepted(acceptance)
  #expect(state.outgoing.first?.input == nil)
  let candidate = try #require(
    state.outgoing.inputClosureFrontier(conversationID: "chat").first)
  #expect(candidate.chatAttemptKey.operationID == "exact-operation")
  #expect(candidate.chatAttemptKey.snapshotID == "snapshot")
  #expect(state.outgoing.inputClosureFrontier(conversationID: "other").isEmpty)
}

@Test func identicalOutgoingAttemptsKeepIndependentReceiptsAndRetryIdentity() {
  var state = ChatReadState()
  state.conversationID = "chat"
  for request in ["first", "second"] {
    state.draft = "Identical"
    state.enqueue(
      PreparedInput(requestID: request, conversationID: "chat", text: state.draft, uploads: []))
  }

  func accepted(_ request: String, _ operation: String, _ lineage: String)
    -> Chapchoo_Conversations_InputAcceptance
  {
    var value = Chapchoo_Conversations_InputAcceptance()
    value.requestID = request
    value.conversationID = "chat"
    value.id = operation
    value.lineageID = lineage
    value.expiresAt = 300_000
    return value
  }

  state.accepted(accepted("first", "old-operation", "first-lineage"))
  state.accepted(accepted("second", "second-operation", "second-lineage"))
  let oldFailure = PendingChatInput(
    text: "Identical", attachments: [],
    receipt: accepted("first", "old-operation", "first-lineage"), failed: true, delivery: nil)
  state.reconcile(PendingPage(inputs: [oldFailure]))
  #expect(state.outgoing.map(\.requestID) == ["first", "second"])
  #expect(state.outgoing.map(\.failed) == [true, false])

  state.outgoing[0].phase = .accepted(accepted("retry", "retry-operation", "first-lineage"))
  state.messages = [
    ChatMessage(
      id: "receipt-1", order: 1, fromUser: true, body: "Identical", attachments: [],
      inputRequestID: "first", inputOperationID: "old-operation"),
    ChatMessage(
      id: "receipt-2", order: 2, fromUser: true, body: "Identical", attachments: [],
      inputRequestID: "second", inputOperationID: "second-operation"),
    ChatMessage(
      id: "receipt-3", order: 3, fromUser: true, body: "Identical", attachments: [],
      inputRequestID: "first", inputOperationID: "old-operation"),
  ]
  state.reconcileMessages()
  #expect(state.messages.map(\.id) == ["receipt-1", "receipt-2", "receipt-3"])
  #expect(state.outgoing.map(\.id) == ["first"])
  #expect(state.outgoing.map(\.requestID) == ["retry"])
}

@Test func anUnacknowledgedRetryOwnsItsBubbleAndReopensBeforeItsParent() throws {
  var state = ChatReadState()
  state.conversationID = "chat"
  let parent = PreparedInput(
    requestID: "old", conversationID: "chat", text: "Preserved", uploads: [],
    expiresAt: Date(timeIntervalSince1970: 1))
  let original = StoredChatAttempt(draft: parent, bubbleID: "old", files: [])
  let child = StoredChatAttempt(
    draft: PreparedInput(
      requestID: "retry", conversationID: "chat", text: parent.text, uploads: [],
      parent: parent.key, expiresAt: Date(timeIntervalSince1970: 31)),
    bubbleID: original.bubbleID, files: [])
  state.enqueue(parent, stored: original)
  state.outgoing[0].phase = .failed
  let failed = try #require(state.outgoing.first)
  state.submitRetry(child, replacing: failed.requestID)

  var acceptance = Chapchoo_Conversations_InputAcceptance()
  acceptance.id = "original-operation"
  acceptance.requestID = parent.requestID
  acceptance.conversationID = "chat"
  acceptance.expiresAt = 1_000
  state.reconcile(
    PendingPage(inputs: [
      PendingChatInput(
        text: parent.text, attachments: [], receipt: acceptance,
        failed: true, delivery: nil)
    ]))
  #expect(state.outgoing.map(\.id) == [original.bubbleID])
  #expect(state.outgoing.map(\.requestID) == [child.draft.requestID])
  #expect(state.outgoing.first?.failed == false)
  #expect(StoredChatAttempt.latestByBubble([original, child]).map(\.draft.requestID) == ["retry"])

  state.rejectRetry(child, restoring: failed)
  #expect(state.outgoing.first?.requestID == parent.requestID)
  #expect(state.outgoing.first?.failed == true)
}

@Test func retryUploadUsesOnlyTheRemainingAttemptTime() throws {
  let now = Date(timeIntervalSince1970: 100)
  let deadline = Date(timeIntervalSince1970: 130)
  #expect(try ActiveClient.chatUploadDeadline(expiresAt: nil, now: now).timeout == .seconds(120))
  #expect(
    try ActiveClient.chatUploadDeadline(expiresAt: deadline, now: now).timeout == .seconds(30))
  #expect(
    try ActiveClient.chatUploadDeadline(
      expiresAt: deadline, now: Date(timeIntervalSince1970: 124)
    ).timeout == .seconds(6)
  )
  #expect(throws: ClientFailure.self) {
    try ActiveClient.chatUploadDeadline(expiresAt: deadline, now: deadline)
  }
}

@Test @MainActor func expiredRetryReleasesOnlyItsOwnRecoveryAction() async throws {
  let address = try #require(URL(string: "https://fixture.example.invalid"))
  let server = VerifiedServer(address: address, clientOrigin: address, fingerprint: nil)
  let scope = AgentReadScope(
    session: SessionScope(destination: server, accountID: "account"),
    workspaceID: "workspace", agentID: "agent")
  let reads = ClientReadStore()
  let first = try #require(reads.beginInput(scope, "bubble"))
  let events = AsyncStream<Void>.makeStream()
  let stalled = Task { for await _ in events.stream {} }
  reads.trackInput(stalled, scope: scope, bubbleID: "bubble", owner: first)
  #expect(reads.inputBusy(scope, "bubble"))

  reads.cancelInput(scope, "bubble", owner: first)
  #expect(stalled.isCancelled)
  #expect(!reads.inputBusy(scope, "bubble"))
  let next = try #require(reads.beginInput(scope, "bubble"))
  reads.finishInput(scope, "bubble", owner: first)
  reads.cancelInput(scope, "bubble", owner: first)
  #expect(reads.inputBusy(scope, "bubble"))
  reads.finishInput(scope, "bubble", owner: next)
  #expect(!reads.inputBusy(scope, "bubble"))
  events.continuation.finish()
  await stalled.value
}

@Test func failedInputRetainsOriginalTextUntilExplicitRemoval() {
  var state = ChatReadState()
  var receipt = Chapchoo_Conversations_InputAcceptance()
  receipt.id = "operation"
  receipt.requestID = "send"
  receipt.conversationID = "chat"
  let failed = PendingChatInput(
    text: "Retain me", attachments: [], receipt: receipt, failed: true, delivery: nil)
  #expect(!failed.mayHaveBeenDelivered)
  let possible = PendingChatInput(
    text: "Retain me", attachments: [], receipt: receipt, failed: true,
    delivery: .possibleForwarding(.init()))
  #expect(possible.mayHaveBeenDelivered)
  state.reconcile(PendingPage(inputs: [possible]))
  #expect(state.outgoing.first?.input?.mayHaveBeenDelivered == true)
  state.reconcile(PendingPage(inputs: [failed]))
  #expect(state.outgoing.first?.input?.mayHaveBeenDelivered == false)
  state.reconcile(PendingPage())
  #expect(state.outgoing.first?.text == "Retain me")
  #expect(state.outgoing.first?.failed == true)
  #expect(state.outgoing.first?.recovery == .choose)
  state.reconcile(PendingPage(closed: ["operation"]))
  #expect(state.outgoing.isEmpty)
}

@Test func selectingAWorkRecordPausesFollowingUntilReturningToLatest() {
  var scroll = TranscriptScroll(selected: "record-7")
  #expect(scroll.readingAnchor == "record-7")
  #expect(!scroll.unseen)
  scroll.receivedLatest()
  #expect(scroll.unseen)
  #expect(scroll.readingAnchor == "record-7")
  scroll.follow()
  #expect(scroll.following)
  #expect(scroll.readingAnchor == nil)
  #expect(!scroll.unseen)
}

@Test func readingCancelsAnUnmeasuredJumpBeforeTheRowArrives() {
  var scroll = TranscriptScroll(selected: "older")
  scroll.follow(measuring: "latest")
  #expect(scroll.position.viewID(type: String.self) == "latest")
  #expect(scroll.measuring == "latest")
  scroll.updateReadingGesture(atBottom: false)
  #expect(scroll.measuring == nil)
  #expect(!scroll.following)
}

@Test func sendingWhileReadingResumesFollowingThroughReceiptAndReply() {
  var scroll = TranscriptScroll()
  scroll.beginReading()
  scroll.receivedLatest()
  #expect(!scroll.following)
  #expect(scroll.unseen)
  scroll.follow()
  scroll.receivedLatest()
  scroll.receivedLatest()
  #expect(scroll.following)
  #expect(!scroll.unseen)
}

@Test func aSwipeEndingAboveLatestPausesFollowingWithoutAnIntermediateDrag() {
  var scroll = TranscriptScroll()
  scroll.finishReadingGesture(atBottom: false)
  #expect(!scroll.following)
  #expect(!scroll.unseen)
  scroll.receivedLatest()
  #expect(scroll.unseen)
  scroll.finishReadingGesture(atBottom: true)
  #expect(scroll.following)
  #expect(!scroll.unseen)
}

@Test func draggingPastLatestKeepsFollowingWithoutShowingReturnAction() {
  var scroll = TranscriptScroll()
  scroll.updateReadingGesture(atBottom: true)
  #expect(scroll.following)
  scroll.receivedLatest()
  #expect(!scroll.unseen)
  scroll.updateReadingGesture(atBottom: false)
  #expect(!scroll.following)
  scroll.updateReadingGesture(atBottom: true)
  #expect(scroll.following)
}

@Test func outgoingRecoveryOnlyOffersApplicableActions() {
  var receipt = Chapchoo_Conversations_InputAcceptance()
  receipt.requestID = "request"
  var item = OutgoingMessage(
    id: receipt.requestID, text: "Hello", attachments: [], phase: .submitting)
  #expect(item.recovery == nil)
  item.phase = .failed
  #expect(item.recovery == .choose)
  item.phase = .accepted(receipt)
  #expect(item.recovery == nil)
  var input = PendingChatInput(
    text: item.text, attachments: [], receipt: receipt, failed: false, delivery: nil)
  item.phase = .retained(input)
  #expect(item.recovery == nil)
  input.needsResume = true
  item.phase = .retained(input)
  #expect(item.recovery == .resume)
}

@Test func onlyNewMessagesSlideIntoTheTranscript() {
  let head = TranscriptHead(
    conversationID: "conversation", order: 5, pending: ["send"], questions: [])
  func message(_ order: Int64, request: String? = nil) -> ChatMessage {
    ChatMessage(
      id: "receipt", order: order, fromUser: request != nil, body: "Hello",
      attachments: [], inputRequestID: request)
  }
  #expect(!head.precedes(message(2)))
  #expect(!head.precedes(message(5)))
  #expect(!head.precedes(message(6, request: "send")))
  #expect(head.precedes(message(6, request: "another-device")))
  #expect(head.precedes(message(7)))
}

@MainActor
private func readObservation(
  _ range: ClosedRange<Int64>, jump: Bool = false
) -> ChatModel.ReadObservation {
  func receipt(_ order: Int64) -> ChatMessage {
    ChatMessage(
      id: "receipt-\(order)", order: order, fromUser: false, body: "",
      attachments: [], inputRequestID: nil)
  }
  return ChatModel.ReadObservation(
    conversation: "conversation", first: receipt(range.lowerBound),
    last: receipt(range.upperBound), jump: jump)
}

@MainActor
@Test func ordinaryReadingRespectsAnUnreadGapWhileAnExplicitJumpCanCrossIt() {
  var state = AgentNotificationState()
  state.firstUnread.receiptID = "receipt-1"
  state.firstUnread.order = 1

  #expect(readObservation(1...10).canAdvance(state))
  #expect(!readObservation(11...20).canAdvance(state))
  #expect(readObservation(11...20, jump: true).canAdvance(state))
}

@MainActor
@Test func queuedAdjacentRangesAdvanceAfterThePreviousReadSettles() throws {
  let evidence = try #require(readObservation(11...20).joining(readObservation(21...30)))
  var state = AgentNotificationState()
  state.firstUnread.receiptID = "receipt-1"
  state.firstUnread.order = 1

  #expect(evidence.first.order == 11)
  #expect(evidence.last.order == 30)
  #expect(!evidence.canAdvance(state))

  state.readThrough = 10
  #expect(evidence.canAdvance(state))
  #expect(readObservation(11...20).joining(readObservation(22...30)) == nil)
  #expect(readObservation(11...20).joining(readObservation(21...30, jump: true)) == nil)
}

@MainActor
@Test func theSameViewportCanAdvanceAfterAnotherDeviceReadsTheGap() {
  let observation = readObservation(11...20)
  var state = AgentNotificationState()
  state.firstUnread.receiptID = "receipt-1"
  state.firstUnread.order = 1
  let visibleOnly = ChatModel.ReadAcknowledgement(observation, state: state)

  state.readThrough = 10
  state.firstUnread.receiptID = "receipt-11"
  state.firstUnread.order = 11
  let advances = ChatModel.ReadAcknowledgement(observation, state: state)

  #expect(!visibleOnly.advances)
  #expect(advances.advances)
  #expect(visibleOnly != advances)
  #expect(advances == ChatModel.ReadAcknowledgement(observation, state: state))
}

@MainActor
@Test func notificationRequestRetriesTransientFailuresBeforeReturningTheResult() async throws {
  var attempts = 0
  var waits: [Duration] = []
  let request: @MainActor () async throws -> Int = {
    attempts += 1
    if attempts < 3 { throw ClientFailure.unavailable }
    return 12
  }
  let unreadTotal = try await retryNotificationRequest(wait: { waits.append($0) }, request)
  #expect(unreadTotal == 12)
  #expect(attempts == 3)
  #expect(waits == [.milliseconds(500), .milliseconds(1_500)])
}

@Test func workStatusWaitsForScheduledRetriesBeforeWarning() {
  var recovery = WorkStatusRecovery()
  for _ in 0..<12 { recovery.failed(retry: false) }
  #expect(recovery.presentation == .refreshing())
  for _ in 0..<2 {
    recovery.failed(retry: true)
    #expect(recovery.presentation == .refreshing())
  }
  recovery.failed(retry: true)
  guard case .status = recovery.presentation else {
    Issue.record("Expected a warning after three unsuccessful retries")
    return
  }
  recovery.failed(retry: false)
  #expect(recovery.presentation.label != nil)
}

@Test @MainActor
func openingNotificationWaitsForConnectionAndMatchingReceipt() async throws {
  let target = VerifiedNotification(
    agentId: "agent", conversationId: "fixture-conversation", teamId: "team", receiptOrder: 1,
    registrationId: "registration", generation: 1, kind: .message, sourceId: "message-1",
    expiresAt: 1, title: "Message", preview: nil)
  var reader = MessagePageReader()
  for frame in messageFrames(for: "body") { try reader.read(frame) }
  let page = try reader.finish()
  var waits = 0
  var reads = 0
  let result = try await loadNotification(
    connected: { waits > 0 }, wait: { _ in waits += 1 },
    request: {
      reads += 1
      let current =
        reads == 1
        ? ChatMessagePage(
          conversationID: page.conversationID, head: 0, matchesCache: false,
          reset: false, messages: []) : page
      try target.verify(current)
      return current
    })
  #expect(waits == 2)
  #expect(reads == 2)
  #expect(result.messages.first?.id == target.sourceId)
  let different = ChatMessagePage(
    conversationID: page.conversationID, head: page.head, matchesCache: false,
    reset: false, messages: Array(page.messages.dropFirst()))
  #expect(throws: ClientFailure.self) { try target.verify(different) }
}

@Test @MainActor
func disconnectedNotificationExhaustsRetriesWithoutReading() async {
  var waits: [Duration] = []
  do {
    _ = try await loadNotification(
      connected: { false }, wait: { waits.append($0) },
      request: {
        Issue.record("A disconnected client must not read messages")
      })
    Issue.record("Expected a retryable connection failure")
  } catch ClientFailure.unavailable {
    #expect(waits == [.milliseconds(500), .milliseconds(1_500), .seconds(3)])
  } catch {
    Issue.record(error)
  }
}

@Test func notificationPagePreservesAdjacentHistoryWithoutJoiningDifferentConversations() {
  let rows = (322...323).map { order in
    ChatMessage(
      id: "m-\(order)", order: Int64(order), fromUser: false, body: "Body",
      attachments: [], inputRequestID: nil)
  }
  let page = ChatMessagePage(
    conversationID: "chat", head: 323, matchesCache: false, reset: false,
    messages: Array(rows.suffix(1)))
  var state = ChatReadState(conversationID: "chat", messages: Array(rows.prefix(1)))
  state.applyNotificationPage(page)
  #expect(state.messages == rows)
  #expect(state.loaded)
  state = ChatReadState(conversationID: "another", messages: Array(rows.prefix(1)))
  state.applyNotificationPage(page)
  #expect(state.messages == page.messages)
}

@Test @MainActor
func showingTheMessageCannotFinishAPendingReply() throws {
  let address = try #require(URL(string: "https://test.invalid"))
  let scope = SessionScope(
    destination: VerifiedServer(address: address, clientOrigin: address, fingerprint: nil),
    accountID: "account")
  let target = VerifiedNotification(
    agentId: "agent", conversationId: "conversation", teamId: "team", receiptOrder: 1,
    registrationId: "registration", generation: 1, kind: .message, sourceId: "message-1",
    expiresAt: 1, title: "Message", preview: nil)
  let reply = PendingNotificationReply(
    id: "reply", scope: scope, agentID: "agent", conversationID: "conversation",
    text: "Reply", state: .attempted)
  #expect(IOSPush.Intent(scope: scope, notification: target, reply: nil).finishesOnVisibility)
  #expect(!IOSPush.Intent(scope: scope, notification: target, reply: reply).finishesOnVisibility)
}

@Test @MainActor
func historyShowsMissingSummaryAndUnknownItemType() {
  var metadata = Chapchoo_Conversations_RecordMetadata()
  metadata.nativeID = "app-server:turn:id"
  metadata.kind = .thought
  let thought = WorkRecordPresentation(
    AgentWorkRecord(metadata: metadata),
    fields: [
      AgentWorkField(kind: .status, body: "completed")
    ])
  #expect(thought.preview == String(localized: "No summary"))
  metadata.kind = .notice
  let notice = WorkRecordPresentation(
    AgentWorkRecord(metadata: metadata),
    fields: [
      AgentWorkField(kind: .title, body: "workspaceSync"),
      AgentWorkField(kind: .status, body: "in_progress"),
    ])
  #expect(notice.preview == "workspaceSync")
  #expect(notice.running)
}
