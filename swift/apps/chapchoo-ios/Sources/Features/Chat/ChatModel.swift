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
  private var statusRecovery = WorkStatusRecovery()
  var verifiedConnection: Bool { active.changes.connected }
  var connected: Bool { statusAvailable && verifiedConnection }
  private(set) var lostAccess = false
  private(set) var loadingOlder = false
  private(set) var completedStart = false
  private(set) var working = false
  var pending: [OutgoingMessage] {
    session.reads.outgoingMessages(scope).filter {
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
  private var batchSize = 0
  private var selectionIssue: UploadIssue?

  var uploadProgress: UploadProgress? {
    guard batchSize > 0, uploads.count >= batchSize else { return nil }
    return UploadProgress(uploads.suffix(batchSize))
  }

  var attachmentIssue: UploadIssue? {
    if !canUpload && (!uploads.isEmpty || selectionIssue == .unavailable) { return .unavailable }
    if selectionIssue == .unavailable { return uploads.uploadIssue }
    return selectionIssue ?? uploads.uploadIssue
  }
  private var transcriptInterrupted = false
  private(set) var headlineError: String?
  private(set) var operationError: String?
  private(set) var activityReadFailed = false

  private(set) var scrollingTo: String?
  var original: AttachmentPreview?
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
      return statusRecovery.presentation
    }
    if current.conversation.workspaceMaintenance {
      return .status(String(localized: "Moving workspaces"))
    }
    if let headlineError { return .issue(headlineError) }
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
    !lostAccess && verifiedConnection && current?.conversation.workspaceMaintenance != true
      && current?.canSend == true
  }
  var canSubmitDraft: Bool {
    canSend
      && (uploads.isEmpty || (canUpload && uploads.readyIDs != nil))
      && PreparedInput.acceptsText(draft)
  }
  var canUpload: Bool { !lostAccess && verifiedConnection && current?.canUpload == true }
  var visibleMessages: [ChatMessage] { state.messages }
  var verifiedJumpTail: ChatMessage? {
    guard !readingMessages, let last = state.messages.last, last.order == verifiedTranscriptHead
    else { return nil }
    return last
  }
  var initialAnchor: String? { state.firstVisibleID }
  var hasOlder: Bool { (state.messages.first?.order ?? 0) > 1 && !reachedStart }

  private var action: Task<Void, Never>?
  private var olderAction: Task<Void, Never>?
  private var uploadAction: Task<Void, Never>?
  private var readingMessages = false
  private var queuedMessages = false
  private var readingStatus = false
  private var queuedStatus = false
  private var inputRevision = 0
  private var foreground = false
  private var latestPage: ChatMessagePage?
  private var verifiedTranscriptHead: Int64?
  private var reachedStart = false
  private(set) var notificationState: AgentNotificationState?
  private(set) var unreadMarker: String?
  private(set) var mutingNotifications = false
  private var openedNotifications = false
  private var openingUnread: Chapchoo_Conversations_ReceiptPosition?
  private(set) var notificationVisit: UUID?
  private var unreadConversation: String?
  private var readingNotificationState = false
  private var queuedNotificationState = false
  private var notificationReadFailed = false
  private var readAcknowledgement: Task<Void, Never>?
  private var readAcknowledgementVersion = 0
  private var lastAcknowledgement: ReadAcknowledgement?
  private var queuedObservations: [ReadObservation] = []

  struct ReadObservation: Equatable {
    let conversation: String
    let first: ChatMessage
    let last: ChatMessage
    let jump: Bool

    func joining(_ next: Self) -> Self? {
      guard conversation == next.conversation, !jump, !next.jump,
        next.first.order - 1 <= last.order, first.order - 1 <= next.last.order
      else { return nil }
      return Self(
        conversation: conversation, first: first.order < next.first.order ? first : next.first,
        last: last.order > next.last.order ? last : next.last, jump: false)
    }

    func canAdvance(_ state: AgentNotificationState) -> Bool {
      let firstUnread = state.firstUnread.order
      return jump || !state.hasFirstUnread || first.order - 1 <= state.readThrough
        || (first.order <= firstUnread && firstUnread <= last.order)
    }
  }

  struct ReadAcknowledgement: Equatable {
    let observation: ReadObservation
    let advances: Bool

    init(_ observation: ReadObservation, state: AgentNotificationState) {
      self.observation = observation
      advances = observation.canAdvance(state)
    }
  }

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
    foreground = true
    await restoreAttempts()
    async let preparation: Void = prepareIfNeeded()
    if latestPage == nil {
      let cached = await session.reads.cachedPage(scope)
      if latestPage == nil { latestPage = cached }
    }
    guard !Task.isCancelled else { return }
    let changes = active.changes.updates(.agent(initialAgent.id), initial: false)
    await refreshNotifications()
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
      if verifiedConnection { await restoreAttempts() }
      async let notifications: Void = refreshNotifications()
      _ = await (messages, status, notifications)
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
  private var recoveringNotifications = false

  // Keep the task identity stable through pagination, activity details and
  // queued reads even when an intermediate response clears an error.
  var recoveryActive: Bool { recovering || needsReadRecovery }

  private var needsReadRecovery: Bool {
    !lostAccess && active.changes.connected
      && (transcriptInterrupted || headlineError != nil || (completedStart && !statusAvailable)
        || activityReadFailed)
  }

  var notificationRecoveryActive: Bool { recoveringNotifications || needsNotificationRecovery }

  private var needsNotificationRecovery: Bool {
    !lostAccess && active.changes.connected && notificationReadFailed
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
      if (!statusAvailable || activityReadFailed) && !readingStatus {
        await refreshStatus(retry: true)
      }
      delay = min(15_000, delay * 2)
    }
  }

  func recoverNotifications() async {
    guard needsNotificationRecovery, !Task.isCancelled else { return }
    recoveringNotifications = true
    defer { recoveringNotifications = false }
    var delay = 500
    while needsNotificationRecovery && session.isCurrent(active) {
      do {
        try await Task.sleep(for: .milliseconds(delay))
      } catch {
        return
      }
      guard !Task.isCancelled, needsNotificationRecovery, session.isCurrent(active) else { return }
      await refreshNotifications()
      if openingUnread != nil { await refreshMessages() }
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
    verifiedTranscriptHead = nil
    do {
      var previous = latestPage
      var window: Int64?
      let visit = notificationVisit
      if let anchor = openingUnread {
        if !state.messages.contains(where: { $0.id == anchor.receiptID }),
          let conversation = unreadConversation, anchor.order > 0
        {
          let page = try await active.readMessages(
            agent: agent, conversationID: conversation, after: anchor.order - 1)
          try Task.checkCancellation()
          guard !lostAccess, session.isCurrent(active), visit == notificationVisit else { return }
          if page.conversationID == conversation, page.messages.first?.id == anchor.receiptID {
            state.conversationID = page.conversationID
            state.messages = page.messages
            state.loaded = true
            updateOutgoing { $0.reconcileMessages() }
            reachedStart = false
            previous = page.checkpoint(retaining: page.messages)
            latestPage = previous
            if let last = page.messages.last, last.order < page.head { window = page.head }
          }
        }
        openingUnread = nil
        if state.messages.contains(where: { $0.id == anchor.receiptID }) {
          state.firstVisibleID = anchor.receiptID
          scrollingTo = anchor.receiptID
        } else {
          unreadMarker = nil
        }
      }
      repeat {
        let page = try await active.readMessages(agent: agent, cache: previous, through: window)
        try Task.checkCancellation()
        guard !lostAccess, session.isCurrent(active), visit == notificationVisit else { return }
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
        updateOutgoing { $0.reconcileMessages() }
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
          verifiedTranscriptHead = page.head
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

  // Invalidate outstanding reads before applying the already verified notification page.
  func revealNotification(_ visit: OpenedNotification) {
    guard let page = visit.page, let first = page.messages.first,
      visit.target.agentId == agent.id, !lostAccess, session.isCurrent(active)
    else { return }
    notificationVisit = visit.id
    openingUnread = nil
    scrollingTo = nil
    if state.conversationID != page.conversationID
      || !state.messages.contains(where: { $0.id == first.id && $0.order == first.order })
    {
      olderAction?.cancel()
      loadingOlder = false
      reachedStart = false
      state.applyNotificationPage(page)
      latestPage = page.checkpoint(
        retaining: Array(state.messages.suffix(ChatMessagePage.batchSize)))
      verifiedTranscriptHead = nil
    }
    state.firstVisibleID = first.id
    retain()
  }

  func refreshStatus(retry: Bool = false) async {
    guard !lostAccess, session.isCurrent(active) else { return }
    if readingStatus {
      queuedStatus = true
      return
    }
    readingStatus = true
    defer { readingStatus = false }
    var isRetry = retry
    repeat {
      queuedStatus = false
      await readStatus(retry: isRetry)
      isRetry = false
    } while queuedStatus && !Task.isCancelled && !lostAccess && session.isCurrent(active)
  }

  private func readStatus(retry: Bool) async {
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
      if !conversation.isEmpty,
        uploads.contains(where: { file in
          guard let receipt = file.receipt else { return false }
          return receipt.conversationID != conversation
        })
      {
        uploads.invalidateReceipts()
      }
      await refreshActivityDetails(
        snapshot, needsAnswer: live.foreground == .requiresAction, retry: retry)
    } catch is CancellationError {
      return
    } catch ClientFailure.sessionExpired {
      session.reauthenticate(active)
    } catch let error as RPCError where error.code == .notFound || error.code == .permissionDenied {
      loseAccess()
    } catch {
      guard !Task.isCancelled, !lostAccess else { return }
      statusRecovery.failed(retry: retry)
      statusAvailable = false
      completedStart = true
    }
  }

  private func refreshActivityDetails(
    _ snapshot: ChatSnapshot, needsAnswer: Bool, retry: Bool
  ) async {
    do {
      let revision = inputRevision
      let cached = pending.compactMap(\.input)
      let known = pending.inputClosureFrontier(
        conversationID: snapshot.capture.conversationID)
      async let inputs = active.pendingInputs(snapshot, cached: cached, known: known.map(\.id))
      async let requests = needsAnswer ? active.liveQuestions(snapshot) : []
      let (nextInputs, nextQuestions) = try await (inputs, requests)
      try Task.checkCancellation()
      guard !lostAccess, session.isCurrent(active) else { return }
      let verifiedClosed = try await resolvedClosures(nextInputs.closed, known: known)
      try Task.checkCancellation()
      guard !lostAccess, session.isCurrent(active) else { return }
      if revision == inputRevision {
        updateOutgoing { state in
          state.reconcile(nextInputs)
          state.outgoing.removeAll { item in
            item.receipt.map { verifiedClosed.contains($0.id) } == true
          }
        }
      }
      retain()
      questions = nextQuestions
      statusRecovery = WorkStatusRecovery()
      activityReadFailed = false
    } catch is CancellationError {
      return
    } catch ClientFailure.sessionExpired {
      session.reauthenticate(active)
    } catch {
      guard !Task.isCancelled, !lostAccess, session.isCurrent(active) else { return }
      // An activity read can race a request being resolved or its capture closing.
      // Keep the verified Computer state and retry only while the read is unhealthy.
      statusRecovery.failed(retry: retry)
      activityReadFailed = true
    }
  }

  private func resolvedClosures(
    _ closed: Set<String>, known: [Chapchoo_Conversations_InputAcceptance]
  ) async throws -> Set<String> {
    var verified: Set<String> = []
    for receipt in known where receipt.hasExpiresAt && closed.contains(receipt.id) {
      try Task.checkCancellation()
      let outcome = try await active.readAttempt(receipt.chatAttemptKey, agent: agent)
      guard outcome.acceptance.id == receipt.id else { throw ClientFailure.invalidResponse }
      if outcome.disposition == .delivered || outcome.disposition == .closed {
        verified.insert(receipt.id)
      }
    }
    return verified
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
    verifiedTranscriptHead = nil
    notificationState = nil
    unreadMarker = nil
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
        guard state.messages.first?.id == before.id else { return }
        if page.messages.isEmpty { reachedStart = true }
        let orders = Set(state.messages.map(\.order))
        state.messages.insert(
          contentsOf: page.messages.filter { !orders.contains($0.order) }, at: 0)
        retain()
      } catch {
        if !Task.isCancelled { recordOperationFailure(error) }
      }
    }
  }

  func visibleAnchorChanged(_ id: String?) {
    state.firstVisibleID = id
    retain()
  }

  private func refreshNotifications() async {
    if readingNotificationState {
      queuedNotificationState = true
      return
    }
    readingNotificationState = true
    defer { readingNotificationState = false }
    repeat {
      queuedNotificationState = false
      do {
        let page = try await active.notificationState(agentID: initialAgent.id, limit: 1)
        try Task.checkCancellation()
        guard session.isCurrent(active), !lostAccess else { return }
        guard let state = page.agents.first, state.agentID == initialAgent.id else { return }
        notificationReadFailed = false
        if let previous = notificationState, previous.conversationID == state.conversationID,
          previous.readThrough > state.readThrough
        {
          continue
        }
        notificationState = state
        if !openedNotifications {
          openedNotifications = true
          if state.hasFirstUnread, state.hasConversationID {
            unreadMarker = state.firstUnread.receiptID
            unreadConversation = state.conversationID
            if notificationVisit == nil { openingUnread = state.firstUnread }
          }
        }
      } catch is CancellationError {
        return
      } catch ClientFailure.sessionExpired {
        if session.isCurrent(active) { session.reauthenticate(active) }
        return
      } catch {
        if !Task.isCancelled && session.isCurrent(active) && !lostAccess {
          notificationReadFailed = true
        }
        return
      }
    } while queuedNotificationState
  }

  func toggleNotifications() {
    guard let state = notificationState, !mutingNotifications else { return }
    mutingNotifications = true
    Task {
      defer { mutingNotifications = false }
      do {
        let result = try await active.muteNotifications(agentID: agent.id, muted: !state.muted)
        guard session.isCurrent(active), !lostAccess, var current = notificationState else {
          return
        }
        current.muted = result.muted
        notificationState = current
      } catch {
        if session.isCurrent(active), !lostAccess { recordOperationFailure(error) }
      }
    }
  }

  func acknowledge(
    visibleIDs: Set<String>, endingAt: Int64, jump: Bool,
    acknowledged: @escaping @MainActor (String, ClosedRange<Int64>, Int64) -> Void = { _, _, _ in }
  ) {
    guard let notificationState, let conversation = state.conversationID,
      notificationState.hasConversationID, notificationState.conversationID == conversation,
      !lostAccess, session.isCurrent(active)
    else { return }
    let visible = state.messages.filter { visibleIDs.contains($0.id) && $0.order <= endingAt }
    guard let first = visible.first, let last = visible.last else { return }
    if jump, state.messages.last?.id != last.id { return }
    let observation = ReadObservation(
      conversation: conversation, first: first, last: last, jump: jump)
    guard ReadAcknowledgement(observation, state: notificationState) != lastAcknowledgement,
      observation != queuedObservations.last
    else { return }
    if let index = queuedObservations.indices.last,
      let joined = queuedObservations[index].joining(observation)
    {
      queuedObservations[index] = joined
    } else {
      queuedObservations.append(observation)
    }
    guard readAcknowledgement == nil else { return }
    let version = readAcknowledgementVersion
    readAcknowledgement = Task {
      defer { if version == readAcknowledgementVersion { readAcknowledgement = nil } }
      while !queuedObservations.isEmpty && !Task.isCancelled {
        let observation = queuedObservations.removeFirst()
        guard let state = self.notificationState, state.hasConversationID,
          state.conversationID == observation.conversation,
          self.state.conversationID == observation.conversation,
          session.isCurrent(active), !lostAccess
        else { continue }
        let acknowledgement = ReadAcknowledgement(observation, state: state)
        lastAcknowledgement = acknowledgement
        do {
          let updated = try await retryNotificationRequest {
            guard session.isCurrent(active), !lostAccess,
              self.state.conversationID == observation.conversation
            else { throw CancellationError() }
            return try await active.readPosition(
              agentID: agent.id, conversationID: observation.conversation,
              first: observation.first, last: observation.last,
              advances: acknowledgement.advances)
          }
          guard session.isCurrent(active), !lostAccess, !Task.isCancelled else { return }
          acknowledged(
            observation.conversation, observation.first.order...observation.last.order,
            updated.readThrough)
          if updated.conversationID == self.state.conversationID,
            updated.readThrough >= (self.notificationState?.readThrough ?? 0)
          {
            self.notificationState = updated
          }
        } catch is CancellationError {
          if Task.isCancelled { return }
        } catch ClientFailure.sessionExpired {
          if !Task.isCancelled { session.reauthenticate(active) }
          return
        } catch {
          if !Task.isCancelled { lastAcknowledgement = nil }
        }
      }
    }
  }

  @discardableResult
  func send(waitForCallEnd: @escaping @MainActor () async -> Bool = { true }) -> Bool {
    guard let current, canSubmitDraft, let ids = uploads.readyIDs else { return false }
    let captureID = current.capture.conversationID
    let conversationID =
      uploads.first?.receipt?.conversationID ?? (captureID.isEmpty ? nil : captureID)
    let files = uploads.compactMap(\.pinned)
    guard files.count == ids.count,
      uploads.allSatisfy({ $0.receipt?.conversationID == conversationID }),
      captureID.isEmpty || captureID == conversationID
    else { return false }
    let draft = PreparedInput(
      requestID: UUID().uuidString, conversationID: conversationID,
      text: self.draft, uploads: ids,
      snapshotID: current.capture.hasSnapshotID ? current.capture.snapshotID : nil)
    let stored = StoredChatAttempt(draft: draft, bubbleID: draft.requestID, files: files)
    selectionIssue = nil
    updateOutgoing { $0.enqueue(draft, stored: stored) }
    state.draft = ""
    state.uploads = []
    retain()
    startAttempt(stored, waitForCallEnd: waitForCallEnd)
    return true
  }

  func inputBusy(_ item: OutgoingMessage) -> Bool {
    session.reads.inputBusy(scope, item.id)
  }

  private func startAttempt(
    _ original: StoredChatAttempt, stageFiles: Bool = false,
    replacing previous: OutgoingMessage? = nil,
    waitForCallEnd: @escaping @MainActor () async -> Bool = { true }
  ) {
    guard let inputOwner = session.reads.beginInput(scope, original.bubbleID) else { return }
    if let previous {
      inputRevision += 1
      updateOutgoing { $0.submitRetry(original, replacing: previous.requestID) }
    }
    let owner = agent
    let snapshot = current
    let restagesAttachments = stageFiles && !original.files.isEmpty
    let task = Task {
      let deadline = failAtDeadline(original, cancelling: restagesAttachments ? inputOwner : nil)
      defer {
        deadline.cancel()
        session.reads.finishInput(scope, original.bubbleID, owner: inputOwner)
      }
      var item = original
      guard !Task.isCancelled else { return }
      do {
        try await session.reads.attempts.save(item, scope: scope)
      } catch {
        if session.isCurrent(active), !lostAccess, !Task.isCancelled {
          if let previous {
            updateOutgoing { $0.rejectRetry(item, restoring: previous) }
          } else {
            markAttemptFailed(item, issue: UploadIssue.reason(error), storageFailed: true)
          }
        }
        return
      }
      guard session.isCurrent(active), !lostAccess, !Task.isCancelled else { return }
      do {
        guard await waitForCallEnd(), verifiedConnection, Date() < item.draft.expiresAt
        else { throw ClientFailure.unavailable }
        if restagesAttachments, let snapshot {
          item.draft.uploads = []
          for entry in item.files {
            guard Date() < item.draft.expiresAt, session.isCurrent(active), !lostAccess,
              verifiedConnection
            else { throw ClientFailure.unavailable }
            let url = try await session.reads.attempts.file(entry, scope: scope)
            let upload = try await active.uploadChatFile(
              url, name: entry.name, size: entry.size, snapshot: snapshot,
              conversationID: item.draft.conversationID, expiresAt: item.draft.expiresAt
            ) { _ in }
            try Task.checkCancellation()
            guard upload.conversationID == item.draft.conversationID else {
              throw UploadIssue.reselect
            }
            item.draft.uploads.append(upload.id)
          }
          guard session.isCurrent(active), !lostAccess, !Task.isCancelled else { return }
          try await session.reads.attempts.save(item, scope: scope)
        }
        guard session.isCurrent(active), !lostAccess, !Task.isCancelled else { return }
        let receipt = try await active.send(item.draft, agent: owner)
        await settleAttempt(item, receipt: receipt)
      } catch ClientFailure.sessionExpired {
        if session.isCurrent(active), !Task.isCancelled { session.reauthenticate(active) }
      } catch {
        if session.isCurrent(active), !lostAccess, !Task.isCancelled {
          if restagesAttachments, Date() >= item.draft.expiresAt {
            markAttemptFailed(item)
          } else if uncertainClientResult(error) || (error as? RPCError)?.code == .alreadyExists {
            await observeAttempt(item, owner: owner)
          } else if let previous {
            inputRevision += 1
            updateOutgoing { $0.rejectRetry(item, restoring: previous) }
            try? await session.reads.attempts.remove(item.draft.requestID, scope: scope)
          } else {
            markAttemptFailed(item, issue: UploadIssue.reason(error))
          }
        }
      }
    }
    session.reads.trackInput(task, scope: scope, bubbleID: original.bubbleID, owner: inputOwner)
  }

  private func failAtDeadline(
    _ item: StoredChatAttempt, cancelling inputOwner: UUID? = nil
  ) -> Task<Void, Never> {
    Task {
      let delay = max(0, item.draft.expiresAt.timeIntervalSinceNow)
      do { try await Task.sleep(for: .seconds(delay)) } catch { return }
      guard session.isCurrent(active), !lostAccess else { return }
      if let inputOwner { session.reads.cancelInput(scope, item.bubbleID, owner: inputOwner) }
      markAttemptFailed(item)
    }
  }

  private func observeAttempt(_ item: StoredChatAttempt, owner: ClientAgent) async {
    repeat {
      guard session.isCurrent(active), !lostAccess, !Task.isCancelled else { return }
      if verifiedConnection {
        do {
          let answer = try await active.readAttempt(item.draft.key, agent: owner)
          guard session.isCurrent(active), !lostAccess, !Task.isCancelled else { return }
          if answer.disposition == .closed || answer.disposition == .delivered {
            inputRevision += 1
            updateOutgoing { state in
              state.outgoing.removeAll { $0.requestID == item.draft.requestID }
            }
            if answer.disposition == .delivered {
              try? await session.reads.attempts.handOff(item, scope: scope)
            } else {
              try? await session.reads.attempts.remove(item.draft.requestID, scope: scope)
            }
            if foreground {
              await refreshMessages()
              await refreshStatus()
            }
            return
          }
          if answer.hasAcceptance {
            await settleAttempt(item, receipt: answer.acceptance)
            return
          }
          if let parent = item.draft.parent {
            let previous = try await active.readAttempt(parent, agent: owner)
            if previous.hasReplacement {
              await settleAttempt(item, receipt: previous.replacement)
              return
            }
          }
        } catch ClientFailure.sessionExpired {
          session.reauthenticate(active)
          return
        } catch {
          // A read failure leaves this attempt under its original deadline.
        }
      }
      if Date() >= item.draft.expiresAt { break }
      do { try await Task.sleep(for: .seconds(1)) } catch { return }
    } while true
    markAttemptFailed(item)
  }

  private func settleAttempt(
    _ item: StoredChatAttempt, receipt: Chapchoo_Conversations_InputAcceptance
  ) async {
    guard session.isCurrent(active), !lostAccess,
      receipt.requestID == item.draft.requestID || item.draft.parent != nil,
      !receipt.id.isEmpty
    else { return }
    inputRevision += 1
    updateOutgoing { state in
      guard
        let index = state.outgoing.firstIndex(where: {
          $0.id == item.bubbleID
            && ($0.requestID == item.draft.requestID
              || $0.requestID == item.draft.parent?.requestID)
        })
      else { return }
      state.outgoing[index].conversationID = receipt.conversationID
      if state.outgoing[index].input?.receipt.id != receipt.id {
        state.outgoing[index].phase = .accepted(receipt)
      }
      state.outgoing[index].stored = nil
      state.reconcileMessages()
    }
    try? await session.reads.attempts.handOff(item, scope: scope)
    if foreground, session.isCurrent(active) {
      await refreshMessages()
      await refreshStatus()
    }
  }

  private func markAttemptFailed(
    _ item: StoredChatAttempt, issue: UploadIssue? = nil, storageFailed: Bool = false
  ) {
    updateOutgoing { state in
      guard
        let index = state.outgoing.firstIndex(where: {
          $0.id == item.bubbleID && $0.requestID == item.draft.requestID && $0.receipt == nil
        })
      else { return }
      state.outgoing[index].phase = .failed
      state.outgoing[index].stored = item
      state.outgoing[index].storageFailed = storageFailed
      state.outgoing[index].attachmentIssue = issue
    }
  }

  private func restoreAttempts() async {
    guard let saved = try? await session.reads.attempts.attempts(scope) else { return }
    for item in StoredChatAttempt.latestByBubble(saved) {
      guard session.isCurrent(active), !lostAccess else { return }
      let expired = Date() >= item.draft.expiresAt
      updateOutgoing { state in
        guard !state.outgoing.contains(where: { $0.id == item.bubbleID }) else { return }
        state.outgoing.append(
          OutgoingMessage(
            id: item.bubbleID, text: item.draft.text, attachments: item.files.map(\.name),
            conversationID: item.draft.conversationID,
            phase: expired ? .failed : .submitting, stored: item))
        state.reconcileMessages()
      }
      guard !session.reads.inputBusy(scope, item.bubbleID) else { continue }
      if item.removalRequested {
        if verifiedConnection {
          closeAttempt(item.draft.key, bubbleID: item.bubbleID, stored: item)
        }
      } else if let inputOwner = session.reads.beginInput(scope, item.bubbleID) {
        let owner = agent
        let task = Task {
          let deadline = failAtDeadline(item)
          defer {
            deadline.cancel()
            session.reads.finishInput(scope, item.bubbleID, owner: inputOwner)
          }
          await observeAttempt(item, owner: owner)
        }
        session.reads.trackInput(task, scope: scope, bubbleID: item.bubbleID, owner: inputOwner)
      }
    }
  }

  func deletePending(_ outgoing: OutgoingMessage) {
    if let item = outgoing.stored {
      if outgoing.storageFailed {
        updateOutgoing { $0.outgoing.removeAll { $0.requestID == item.draft.requestID } }
        Task { await session.reads.attempts.discardUnownedFiles(item.files, scope: scope) }
      } else {
        closeAttempt(item.draft.key, bubbleID: outgoing.id, stored: item)
      }
      return
    }
    guard let item = outgoing.input, item.failed else { return }
    closeAttempt(item.key, bubbleID: outgoing.id)
  }

  private func closeAttempt(
    _ key: InputAttemptKey, bubbleID: String, stored: StoredChatAttempt? = nil
  ) {
    guard let inputOwner = session.reads.beginInput(scope, bubbleID) else { return }
    let owner = agent
    let task = Task {
      defer { session.reads.finishInput(scope, bubbleID, owner: inputOwner) }
      do {
        if var stored {
          stored.removalRequested = true
          try await session.reads.attempts.save(stored, scope: scope)
        }
        guard verifiedConnection, session.isCurrent(active), !lostAccess, !Task.isCancelled else {
          return
        }
        let answer = try await active.closeAttempt(key, agent: owner)
        guard session.isCurrent(active), !lostAccess, !Task.isCancelled else { return }
        if answer.disposition == .closed || answer.disposition == .delivered {
          if !answer.hasAcceptance, let parent = stored?.draft.parent {
            let previous = try await active.closeAttempt(parent, agent: owner)
            guard previous.disposition == .closed || previous.disposition == .delivered else {
              return
            }
            try? await session.reads.attempts.remove(parent.requestID, scope: scope)
          }
          inputRevision += 1
          updateOutgoing { state in
            state.outgoing.removeAll { $0.id == bubbleID && $0.requestID == key.requestID }
          }
          if let stored {
            try? await session.reads.attempts.handOff(stored, scope: scope)
          } else {
            try? await session.reads.attempts.remove(key.requestID, scope: scope)
          }
        }
        if foreground {
          await refreshMessages()
          await refreshStatus()
        }
      } catch ClientFailure.sessionExpired {
        session.reauthenticate(active)
      } catch {
        if foreground { operationError = ClientModel.message(error) }
      }
    }
    session.reads.trackInput(task, scope: scope, bubbleID: bubbleID, owner: inputOwner)
  }

  func resumePending(_ item: PendingChatInput) {
    guard let current, connected, item.needsResume else { return }
    perform {
      try await self.active.resumeInput(item, snapshot: current)
      await self.refreshStatus()
    }
  }

  func retryPending(_ outgoing: OutgoingMessage) {
    guard let current, canSend, outgoing.failed, !inputBusy(outgoing) else { return }
    guard
      let parent = outgoing.stored?.draft.parent ?? outgoing.stored?.draft.key
        ?? outgoing.input?.key
    else { return }
    let selected = current.capture.conversationID
    let conversationID = parent.conversationID ?? (selected.isEmpty ? nil : selected)
    let draft = PreparedInput(
      requestID: UUID().uuidString, conversationID: conversationID,
      text: outgoing.text, uploads: outgoing.input?.uploadIDs ?? [],
      snapshotID: conversationID != nil && current.capture.hasSnapshotID
        ? current.capture.snapshotID : nil,
      parent: parent)
    let attempt = StoredChatAttempt(
      draft: draft, bubbleID: outgoing.id, files: outgoing.stored?.files ?? [])
    startAttempt(attempt, stageFiles: outgoing.stored != nil, replacing: outgoing)
  }

  func upload(_ selections: [AttachmentSelection]) {
    guard !selections.isEmpty, uploadAction == nil else { return }
    guard let current, canUpload else {
      selectionIssue = .unavailable
      return
    }
    guard uploads.count + selections.count <= ChatUpload.selectionLimit else {
      selectionIssue = .count
      return
    }
    selectionIssue = nil
    let batch = selections.map { ChatUpload(info: AttachmentInfo(name: $0.name)) }
    uploads.append(contentsOf: batch)
    batchSize = batch.count
    uploadAction = Task {
      defer {
        if !Task.isCancelled {
          self.finishUploads()
          self.uploadAction = nil
        }
      }
      for (selection, item) in zip(selections, batch) {
        guard !Task.isCancelled else { return }
        guard self.canUpload, let next = self.uploads.first(where: { $0.id == item.id }),
          case .waiting = next.phase
        else { break }
        do {
          let receipt = try await selection.withFile { url in
            let info = try await AttachmentInfo.read(url, name: item.info.name)
            return try await self.transferUpload(url, info: info, id: item.id, snapshot: current)
          }
          try Task.checkCancellation()
          guard self.session.isCurrent(self.active),
            let index = self.uploads.firstIndex(where: { $0.id == item.id }),
            case .uploading = self.uploads[index].phase
          else { break }
          let target = self.current?.capture.conversationID ?? ""
          guard target.isEmpty || receipt.conversationID == target else {
            throw UploadIssue.reselect
          }
          self.uploads[index].phase = .ready(receipt)
        } catch ClientFailure.sessionExpired {
          self.session.reauthenticate(self.active)
          return
        } catch {
          guard !Task.isCancelled else { return }
          if let index = self.uploads.firstIndex(where: { $0.id == item.id }) {
            self.uploads[index].phase = .failed(UploadIssue.reason(error) ?? .failed)
          }
        }
      }
    }
  }

  private func transferUpload(_ url: URL, info: AttachmentInfo, id: UUID, snapshot: ChatSnapshot)
    async throws -> ChatUploadReceipt
  {
    try Task.checkCancellation()
    guard let size = info.size, canUpload, session.isCurrent(active),
      let index = uploads.firstIndex(where: { $0.id == id }),
      case .waiting = uploads[index].phase
    else { throw UploadIssue.unavailable }
    uploads[index].info = info
    uploads[index].phase = .uploading(0)
    let pinned = try await session.reads.attempts.pin(
      url, name: info.name, size: size, scope: scope)
    guard let index = uploads.firstIndex(where: { $0.id == id }), session.isCurrent(active),
      !lostAccess, !Task.isCancelled
    else {
      await session.reads.attempts.discard(pinned, scope: scope)
      throw CancellationError()
    }
    uploads[index].pinned = pinned
    let immutable = try await session.reads.attempts.file(pinned, scope: scope)
    let captureID = snapshot.capture.conversationID
    let conversationID =
      uploads.compactMap { $0.receipt?.conversationID }.first
      ?? (captureID.isEmpty ? nil : captureID)
    let target = current?.capture.conversationID ?? ""
    guard target.isEmpty || target == conversationID else { throw UploadIssue.reselect }
    return try await active.uploadChatFile(
      immutable, name: info.name, size: size, snapshot: snapshot, conversationID: conversationID
    ) { percent in
      await self.updateUploadProgress(percent, id: id)
    }
  }

  private func updateUploadProgress(_ percent: Int, id: UUID) {
    guard !Task.isCancelled, let index = uploads.firstIndex(where: { $0.id == id }),
      case .uploading = uploads[index].phase
    else { return }
    state.uploads[index].phase = .uploading(percent)
  }

  private func finishUploads() {
    guard batchSize > 0 else { return }
    batchSize = 0
    for index in state.uploads.indices { state.uploads[index].interrupt() }
    retain()
  }

  func removeUpload(_ upload: ChatUpload) {
    uploads.removeAll { $0.id == upload.id }
    if let pinned = upload.pinned {
      Task { await session.reads.attempts.discard(pinned, scope: scope) }
    }
    selectionIssue = nil
  }

  func openOriginal(_ attachment: ChatAttachment, message: ChatMessage) {
    guard let conversationID = state.conversationID else { return }
    original = AttachmentPreview(files: message.attachments, selected: attachment) {
      [weak self] file in
      guard let self else { throw CancellationError() }
      let result: ChatOriginal
      do {
        result = try await self.active.chatOriginal(
          file, message: message, agent: self.agent, conversationID: conversationID)
      } catch ClientFailure.sessionExpired {
        self.session.reauthenticate(self.active)
        throw ClientFailure.sessionExpired
      }
      guard !Task.isCancelled, !self.lostAccess, self.session.isCurrent(self.active),
        self.state.conversationID == conversationID
      else {
        result.remove()
        throw CancellationError()
      }
      return result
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
    foreground = false
    queuedObservations.removeAll()
    lastAcknowledgement = nil
    readAcknowledgementVersion += 1
    readAcknowledgement?.cancel()
    readAcknowledgement = nil
    statusAvailable = false
    statusRecovery = WorkStatusRecovery()
    uploadAction?.cancel()
    uploadAction = nil
    finishUploads()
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

  private func updateOutgoing(_ update: (inout ChatReadState) -> Void) {
    guard !lostAccess, session.isCurrent(active) else { return }
    session.reads.updateOutgoing(scope) { outgoing in
      var snapshot = state
      snapshot.outgoing = outgoing
      update(&snapshot)
      outgoing = snapshot.outgoing
    }
  }

  private func retain() {
    if !lostAccess, session.isCurrent(active) { session.reads[scope] = state }
  }
}
