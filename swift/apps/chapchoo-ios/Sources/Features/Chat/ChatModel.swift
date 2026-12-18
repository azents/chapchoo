import Foundation
import GRPCCore
import Observation

@MainActor
@Observable
final class ChatModel {
  private let initialAgent: ClientAgent
  private let active: ActiveClient
  private let session: ClientModel
  private let scope: AgentReadScope

  private(set) var current: ChatSnapshot?
  private(set) var state: ChatReadState
  private var statusAvailable = false
  var connected: Bool { statusAvailable && active.changes.connected }
  private(set) var lostAccess = false
  private(set) var loadingOlder = false
  private(set) var completedStart = false
  private(set) var working = false
  var pending: [OutgoingMessage] {
    state.outgoing.filter {
      $0.conversationID == nil || state.conversationID == nil
        || $0.conversationID == state.conversationID
    }
  }
  private(set) var questions: [LiveChatQuestion] = []
  private(set) var uploads: [ChatUpload] {
    get { state.uploads }
    set {
      state.uploads = newValue
      retain()
    }
  }
  private(set) var uploadProgress: Int?
  private var transcriptInterrupted = false
  private(set) var headlineError: String?
  private(set) var operationError: String?
  private(set) var activityReadFailed = false

  var unconfirmed: PreparedInput? { state.unconfirmed }
  var setAside: [PreparedInput] { state.setAside }
  var draftMatchesUnconfirmed: Bool {
    state.setAside.contains { $0.text == draft && $0.uploads == uploads.map(\.id) }
  }
  private(set) var scrollingTo: String?
  var original: ChatOriginal?
  var draft: String {
    get { state.draft }
    set {
      state.draft = newValue
      retain()
    }
  }

  var agent: ClientAgent { current?.record.agent ?? initialAgent }
  var activityPresentation: ChatActivityPresentation {
    if transcriptInterrupted || (completedStart && !active.changes.connected) {
      return .status(String(localized: "Connection unavailable"))
    }
    guard completedStart else { return .refreshing() }
    guard let current, statusAvailable, !activityReadFailed else {
      return .status(String(localized: "Could not refresh work status."))
    }
    if current.conversation.workspaceMaintenance {
      return .status(String(localized: "Moving workspaces"))
    }
    if let headlineError { return .issue(headlineError) }
    if state.unconfirmed != nil && !working { return .refreshing() }
    return current.activityPresentation
  }

  var canStop: Bool {
    guard let observed = current?.conversation.observedNative else { return false }
    return connected && !working && observed.hasTarget && observed.hasWorkID
  }

  var showsStart: Bool {
    guard let computer = current?.record.computer else { return false }
    return computer.kind == .cloud && computer.power == .stopped
  }

  var canStart: Bool {
    showsStart && connected && !working
      && current?.record.computer.actions.contains { $0.action == .start && $0.available } == true
  }

  func startComputer() {
    guard canStart, let record = current?.record else { return }
    perform {
      _ = try await self.active.computerAction(.start, current: record)
      await self.refreshStatus()
    }
  }

  var canSend: Bool {
    !lostAccess && connected && current?.conversation.workspaceMaintenance != true
      && current?.canSend == true
  }
  var canSubmitDraft: Bool {
    canSend && !working && unconfirmed == nil && !draftMatchesUnconfirmed
      && PreparedInput.acceptsText(draft)
  }
  var canUpload: Bool { !lostAccess && connected && current?.canUpload == true }
  var visibleMessages: [ChatMessage] { state.messages }
  var initialAnchor: String? { state.firstVisibleID }
  var hasOlder: Bool { (state.messages.first?.order ?? 0) > 1 && !reachedStart }

  private var action: Task<Void, Never>?
  private var olderAction: Task<Void, Never>?
  private var readingMessages = false
  private var queuedMessages = false
  private var readingStatus = false
  private var queuedStatus = false
  private var inputRevision = 0
  private var latestPage: ChatMessagePage?
  private var reachedStart = false

  init(active: ActiveClient, agent: ClientAgent, session: ClientModel) {
    self.active = active
    self.initialAgent = agent
    self.session = session
    self.scope = AgentReadScope(active, agent: agent)
    state = session.reads[scope]
    if let last = state.messages.last, state.conversationID != nil {
      latestPage = ChatMessagePage(
        conversationID: state.conversationID, head: last.order, matchesCache: false,
        reset: false, messages: Array(state.messages.suffix(ChatMessagePage.batchSize)))
    }
  }

  func showWhileActive() async {
    async let preparation: Void = prepareIfNeeded()
    if latestPage == nil {
      latestPage = await session.reads.cachedPage(scope)
    }
    guard !Task.isCancelled else { return }
    let changes = active.changes.updates(.agent(initialAgent.id), initial: false)
    // The transcript belongs to the account and can load while the Mac prepares Codex.
    async let initialMessages: Void = refreshMessages()
    await preparation
    guard !Task.isCancelled, session.isCurrent(active), !lostAccess else { return }
    await refreshStatus()
    await initialMessages
    for await _ in changes {
      guard !Task.isCancelled, session.isCurrent(active), !lostAccess else { return }
      async let messages: Void = refreshMessages()
      async let status: Void = refreshStatus()
      _ = await (messages, status)
    }
  }

  private func prepareIfNeeded() async {
    guard active.isMac else { return }
    do { try await active.prepareMacAgent(initialAgent) } catch {
      if !Task.isCancelled && session.isCurrent(active) {
        recordReadError(error)
      }
    }
  }

  private func recordReadError(_ error: any Error) {
    transcriptInterrupted =
      !active.changes.connected || ClientModel.canReconnect(error) || uncertainClientResult(error)
    headlineError = transcriptInterrupted ? nil : ClientModel.message(error)
  }

  private var recovering = false

  // Keep the task identity stable through pagination, activity details and
  // queued reads even when an intermediate response clears an error.
  var recoveryActive: Bool { recovering || needsReadRecovery }

  private var needsReadRecovery: Bool {
    !lostAccess && active.changes.connected
      && (transcriptInterrupted || headlineError != nil || (completedStart && !statusAvailable)
        || activityReadFailed)
  }

  func recoverReads() async {
    guard needsReadRecovery, !Task.isCancelled else { return }
    recovering = true
    defer { recovering = false }
    var delay = 500
    while needsReadRecovery && session.isCurrent(active) {
      do {
        try await Task.sleep(for: .milliseconds(delay))
      } catch {
        return
      }
      guard !Task.isCancelled, needsReadRecovery, session.isCurrent(active) else { return }
      if (transcriptInterrupted || headlineError != nil) && !readingMessages {
        await refreshMessages()
      }
      guard !Task.isCancelled, needsReadRecovery, session.isCurrent(active) else { return }
      if (!statusAvailable || activityReadFailed) && !readingStatus { await refreshStatus() }
      delay = min(15_000, delay * 2)
    }
  }

  func refreshMessages() async {
    guard !lostAccess, session.isCurrent(active) else { return }
    if readingMessages {
      queuedMessages = true
      return
    }
    readingMessages = true
    defer { readingMessages = false }
    repeat {
      queuedMessages = false
      await readMessages()
    } while queuedMessages && !Task.isCancelled && !lostAccess && session.isCurrent(active)
  }

  private func readMessages() async {
    do {
      var previous = latestPage
      var window: Int64?
      repeat {
        let page = try await active.readMessages(agent: agent, cache: previous, through: window)
        try Task.checkCancellation()
        guard !lostAccess, session.isCurrent(active) else { return }
        let canReuse =
          page.matchesCache && !page.reset && page.conversationID == previous?.conversationID
        let updates = page.messages
        if canReuse, let previous {
          if state.conversationID != page.conversationID || !state.loaded {
            state.messages = previous.messages
          }
          let previousOrder = previous.messages.last?.order ?? 0
          state.messages.append(contentsOf: updates.filter { $0.order > previousOrder })
        } else {
          if let first = updates.first, state.conversationID == page.conversationID,
            let end = state.messages.last, end.order <= page.head,
            let overlap = state.messages.firstIndex(where: {
              $0.id == first.id && $0.order == first.order
            }),
            overlap > 0, state.messages.count - overlap <= updates.count,
            zip(state.messages.dropFirst(overlap), updates).allSatisfy({
              $0.id == $1.id && $0.order == $1.order
            })
          {
            state.messages = Array(state.messages.prefix(overlap)) + updates
          } else {
            state.messages = updates
            reachedStart = false
          }
        }
        state.conversationID = page.conversationID
        state.loaded = true
        state.reconcileMessages()
        transcriptInterrupted = false
        headlineError = nil
        retain()
        let recent = Array(state.messages.suffix(ChatMessagePage.batchSize))
        let newPage = page.checkpoint(retaining: recent)
        latestPage = newPage
        if let last = recent.last, last.order < page.head, !updates.isEmpty {
          previous = newPage
          window = page.head
        } else {
          previous = nil
          if !recent.isEmpty {
            session.reads.storeVerifiedPage(newPage, scope: scope)
          }
        }
      } while previous != nil && window != nil
    } catch is CancellationError {
      return
    } catch ClientFailure.sessionExpired {
      session.reauthenticate(active)
    } catch let error as RPCError where error.code == .notFound || error.code == .permissionDenied {
      loseAccess()
    } catch {
      if !Task.isCancelled { recordReadError(error) }
    }
  }

  func refreshStatus() async {
    guard !lostAccess, session.isCurrent(active) else { return }
    if readingStatus {
      queuedStatus = true
      return
    }
    readingStatus = true
    defer { readingStatus = false }
    repeat {
      queuedStatus = false
      await readStatus()
    } while queuedStatus && !Task.isCancelled && !lostAccess && session.isCurrent(active)
  }

  private func readStatus() async {
    do {
      let snapshot = try await active.chatSnapshot(agent)
      try Task.checkCancellation()
      guard !lostAccess, session.isCurrent(active) else { return }
      if current?.capture.conversationID != snapshot.capture.conversationID {
        questions = []
      }
      current = snapshot
      statusAvailable = true
      completedStart = true
      let live = snapshot.conversation.observedNative
      questions.removeAll { !isCurrentQuestion($0, snapshot: snapshot) }
      let conversation = snapshot.capture.conversationID
      if !conversation.isEmpty {
        uploads.removeAll { $0.conversationID != conversation }
      }
      await refreshActivityDetails(snapshot, needsAnswer: live.foreground == .requiresAction)
    } catch is CancellationError {
      return
    } catch ClientFailure.sessionExpired {
      session.reauthenticate(active)
    } catch let error as RPCError where error.code == .notFound || error.code == .permissionDenied {
      loseAccess()
    } catch {
      guard !Task.isCancelled, !lostAccess else { return }
      statusAvailable = false
      completedStart = true
    }
  }

  private func refreshActivityDetails(_ snapshot: ChatSnapshot, needsAnswer: Bool) async {
    do {
      let revision = inputRevision
      let cached = pending.compactMap(\.input)
      async let inputs = active.pendingInputs(snapshot, cached: cached)
      async let requests = needsAnswer ? active.liveQuestions(snapshot) : []
      let (nextInputs, nextQuestions) = try await (inputs, requests)
      try Task.checkCancellation()
      guard !lostAccess, session.isCurrent(active) else { return }
      if revision == inputRevision { state.reconcile(nextInputs) }
      retain()
      questions = nextQuestions
      activityReadFailed = false
    } catch is CancellationError {
      return
    } catch ClientFailure.sessionExpired {
      session.reauthenticate(active)
    } catch {
      guard !Task.isCancelled, !lostAccess, session.isCurrent(active) else { return }
      // An activity read can race a request being resolved or its capture closing.
      // Keep the verified Computer state and retry only while the read is unhealthy.
      activityReadFailed = true
    }
  }

  func reconnect() {
    session.reconnect(active)
  }

  private func loseAccess() {
    guard session.isCurrent(active), !Task.isCancelled else { return }
    lostAccess = true
    stopForeground()
    current = nil
    questions = []
    uploads = []
    state = ChatReadState()
    latestPage = nil
    session.reads.clear(scope)
  }

  func readOlder() {
    guard let before = state.messages.first, let conversationID = state.conversationID,
      !loadingOlder, !reachedStart
    else { return }
    loadingOlder = true
    olderAction = Task {
      defer { if !Task.isCancelled { loadingOlder = false } }
      do {
        let page = try await active.readMessages(
          agent: agent, conversationID: conversationID, before: before.order)
        try Task.checkCancellation()
        guard !lostAccess, session.isCurrent(active), page.conversationID == state.conversationID
        else { return }
        if page.messages.isEmpty { reachedStart = true }
        let orders = Set(state.messages.map(\.order))
        state.messages.insert(
          contentsOf: page.messages.filter { !orders.contains($0.order) }, at: 0)
        retain()
        scrollingTo = before.id
      } catch {
        if !Task.isCancelled { recordOperationFailure(error) }
      }
    }
  }

  func visibleAnchorChanged(_ id: String?) {
    state.firstVisibleID = id
    retain()
  }

  func send(waitForCallEnd: @escaping @MainActor () async -> Bool = { true }) {
    guard let current, canSubmitDraft else { return }
    let captureID = current.capture.conversationID
    let conversationID = uploads.first?.conversationID ?? (captureID.isEmpty ? nil : captureID)
    guard uploads.allSatisfy({ $0.conversationID == conversationID }),
      captureID.isEmpty || captureID == conversationID
    else { return }
    let submission = PreparedInput(
      requestID: UUID().uuidString, conversationID: conversationID,
      text: draft, uploads: uploads.map(\.id))
    let files = uploads
    state.enqueue(submission)
    retain()
    perform {
      do {
        guard await waitForCallEnd() else {
          if let index = self.state.outgoing.firstIndex(where: { $0.id == submission.requestID }),
            case .submitting = self.state.outgoing[index].phase
          {
            self.state.outgoing[index].phase = .rejected(files)
            self.state.unconfirmed = nil
          }
          self.retain()
          return
        }
        try Task.checkCancellation()
        let receipt = try await self.active.send(submission, snapshot: current)
        try Task.checkCancellation()
        self.state.accepted(receipt)
        self.retain()
        await self.refreshMessages()
        await self.refreshStatus()
      } catch InputResultFailure.notYetConfirmed {
        // Only a receipt or a definitive rejection can settle this bubble.
        await self.refreshMessages()
        await self.refreshStatus()
      } catch {
        if !Task.isCancelled, let status = error as? RPCError,
          [.invalidArgument, .permissionDenied, .failedPrecondition].contains(status.code)
        {
          if let index = self.state.outgoing.firstIndex(where: { $0.id == submission.requestID }),
            case .submitting = self.state.outgoing[index].phase
          {
            self.state.outgoing[index].phase = .rejected(files)
            self.state.unconfirmed = nil
          }
          self.retain()
          return
        }
        throw error
      }
    }
  }

  func confirmDelivery(_ input: PreparedInput) {
    perform {
      do {
        let receipt = try await self.active.findInput(input, agent: self.agent)
        try Task.checkCancellation()
        self.state.accepted(receipt)
        self.retain()
        await self.refreshMessages()
        await self.refreshStatus()
      } catch InputResultFailure.notYetConfirmed {
        // Only a receipt or a definitive rejection can settle this bubble.
        await self.refreshMessages()
        await self.refreshStatus()
      }
    }
  }

  func setAsideUnconfirmed() {
    guard !working, let input = state.unconfirmed else { return }
    state.setAside.append(input)
    state.unconfirmed = nil
    retain()
  }

  func deletePending(_ item: PendingChatInput) {
    guard let current, connected, item.failed else { return }
    perform {
      try await self.active.removeInput(item, snapshot: current)
      try Task.checkCancellation()
      self.inputRevision += 1
      self.state.outgoing.removeAll { $0.id == item.id }
      self.retain()
      await self.refreshStatus()
    }
  }

  func resumePending(_ item: PendingChatInput) {
    guard let current, connected, item.needsResume else { return }
    perform {
      try await self.active.resumeInput(item, snapshot: current)
      await self.refreshStatus()
    }
  }

  func retryPending(_ item: PendingChatInput) {
    guard let current, canSend else { return }
    perform {
      let receipt = try await self.active.retryInput(item, snapshot: current)
      try Task.checkCancellation()
      self.inputRevision += 1
      self.state.outgoing.removeAll { $0.id == item.id || $0.id == receipt.requestID }
      self.state.outgoing.append(
        OutgoingMessage(
          id: receipt.requestID, text: item.text,
          attachments: item.attachments, conversationID: receipt.conversationID,
          phase: .accepted(receipt)))
      self.state.reconcileMessages()
      self.retain()
      await self.refreshMessages()
      await self.refreshStatus()
    }
  }

  func upload(_ url: URL, name: String) {
    guard let current, canUpload else { return }
    perform {
      let item = try await self.transferUpload(url, name: name, snapshot: current)
      try Task.checkCancellation()
      self.uploads.append(item)
    }
  }

  func uploadPhoto(_ data: Data, extension ext: String) {
    guard let current, canUpload else { return }
    perform {
      let path = URL.temporaryDirectory.appending(path: UUID().uuidString + "." + ext)
      try data.write(to: path, options: [.atomic, .completeFileProtection])
      defer { try? FileManager.default.removeItem(at: path) }
      let item = try await self.transferUpload(path, name: "Photo." + ext, snapshot: current)
      try Task.checkCancellation()
      self.uploads.append(item)
    }
  }

  private func transferUpload(_ url: URL, name: String, snapshot: ChatSnapshot) async throws
    -> ChatUpload
  {
    uploadProgress = 0
    defer { if !Task.isCancelled { uploadProgress = nil } }
    let captureID = snapshot.capture.conversationID
    let conversationID = uploads.first?.conversationID ?? (captureID.isEmpty ? nil : captureID)
    let uploaded = try await active.uploadChatFile(
      url, name: name, snapshot: snapshot, conversationID: conversationID
    ) { percent in
      await self.updateUploadProgress(percent)
    }
    try Task.checkCancellation()
    let currentID = current?.capture.conversationID ?? ""
    guard !lostAccess, session.isCurrent(active),
      currentID.isEmpty || uploaded.conversationID == currentID
    else { throw ClientFailure.unavailable }
    return uploaded
  }

  private func updateUploadProgress(_ percent: Int) {
    if !Task.isCancelled, session.isCurrent(active) { uploadProgress = percent }
  }

  func removeUpload(_ upload: ChatUpload) { uploads.removeAll { $0.id == upload.id } }

  func openOriginal(_ attachment: ChatAttachment, message: ChatMessage) {
    guard let conversationID = state.conversationID else { return }
    perform {
      let file = try await self.active.chatOriginal(
        attachment, message: message, agent: self.agent,
        conversationID: conversationID)
      guard !Task.isCancelled, !self.lostAccess, self.session.isCurrent(self.active),
        self.state.conversationID == conversationID
      else {
        file.remove()
        return
      }
      self.original = file
    }
  }

  func stop() {
    guard let current, connected else { return }
    perform {
      try await self.active.stopAgentWork(current)
      await self.refreshStatus()
    }
  }

  func answer(
    _ answer: Chapchoo_Conversations_TypedAnswer, to question: LiveChatQuestion,
    onAccepted: @escaping @MainActor () -> Void
  ) {
    guard connected, let current, isCurrentQuestion(question, snapshot: current),
      questions.contains(where: { $0.id == question.id })
    else { return }
    perform {
      try await self.active.submitAnswer(answer, to: question, agent: self.agent)
      try Task.checkCancellation()
      guard !self.lostAccess, self.session.isCurrent(self.active) else { return }
      self.questions.removeAll { $0.id == question.id }
      onAccepted()
      await self.refreshStatus()
    }
  }

  private func isCurrentQuestion(_ question: LiveChatQuestion, snapshot: ChatSnapshot) -> Bool {
    let live = snapshot.conversation.observedNative
    return live.foreground == .requiresAction && live.hasTarget && live.target == question.target
      && snapshot.capture.conversationID == question.conversationID
  }

  func stopForeground() {
    statusAvailable = false
    uploadProgress = nil
    original?.remove()
    original = nil
    action?.cancel()
    action = nil
    olderAction?.cancel()
    olderAction = nil
    loadingOlder = false
    working = false
  }

  private func recordOperationFailure(_ error: any Error) {
    if ClientModel.canReconnect(error) || uncertainClientResult(error) {
      transcriptInterrupted = true
    } else {
      operationError = ClientModel.message(error)
    }
  }

  private func perform(_ body: @escaping @MainActor () async throws -> Void) {
    guard !working else { return }
    working = true
    operationError = nil
    action = Task {
      defer { if !Task.isCancelled { working = false } }
      do { try await body() } catch is CancellationError {
        return
      } catch ClientFailure.sessionExpired {
        session.reauthenticate(active)
      } catch {
        if !Task.isCancelled { recordOperationFailure(error) }
      }
    }
  }

  func editRejected(_ item: OutgoingMessage) {
    guard case .rejected(let files) = item.phase, draft.isEmpty, uploads.isEmpty, !working else {
      return
    }
    state.outgoing.removeAll { $0.id == item.id }
    state.draft = item.text
    state.uploads = files
    operationError = nil
    retain()
  }

  private func retain() {
    if !lostAccess, session.isCurrent(active) { session.reads[scope] = state }
  }
}
