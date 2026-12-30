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

  var unconfirmed: PreparedInput? { state.unconfirmed }
  var setAside: [PreparedInput] { state.setAside }
  var draftMatchesUnconfirmed: Bool {
    state.setAside.contains { $0.text == draft && $0.uploads == uploads.readyIDs }
  }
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
      && (uploads.isEmpty || (canUpload && uploads.readyIDs != nil))
      && PreparedInput.acceptsText(draft)
  }
  var canUpload: Bool { !lostAccess && connected && current?.canUpload == true }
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
  private var readingMessages = false
  private var queuedMessages = false
  private var readingStatus = false
  private var queuedStatus = false
  private var inputRevision = 0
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
            state.reconcileMessages()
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
      async let inputs = active.pendingInputs(snapshot, cached: cached)
      async let requests = needsAnswer ? active.liveQuestions(snapshot) : []
      let (nextInputs, nextQuestions) = try await (inputs, requests)
      try Task.checkCancellation()
      guard !lostAccess, session.isCurrent(active) else { return }
      if revision == inputRevision { state.reconcile(nextInputs) }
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

  func send(waitForCallEnd: @escaping @MainActor () async -> Bool = { true }) {
    guard let current, canSubmitDraft, let ids = uploads.readyIDs else { return }
    let captureID = current.capture.conversationID
    let conversationID =
      uploads.first?.receipt?.conversationID ?? (captureID.isEmpty ? nil : captureID)
    guard uploads.allSatisfy({ $0.receipt?.conversationID == conversationID }),
      captureID.isEmpty || captureID == conversationID
    else { return }
    let submission = PreparedInput(
      requestID: UUID().uuidString, conversationID: conversationID,
      text: draft, uploads: ids)
    selectionIssue = nil
    let files = uploads
    state.enqueue(submission)
    retain()
    perform {
      do {
        guard await waitForCallEnd() else {
          self.reject(submission, files: files)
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
        let issue = files.isEmpty ? nil : UploadIssue.reason(error)
        let rejected =
          (error as? RPCError).map {
            [.invalidArgument, .permissionDenied, .failedPrecondition].contains($0.code)
          } ?? false
        if !Task.isCancelled, rejected || issue != nil {
          self.reject(submission, files: files, issue: issue)
          return
        }
        throw error
      }
    }
  }

  private func reject(_ submission: PreparedInput, files: [ChatUpload], issue: UploadIssue? = nil) {
    guard let index = state.outgoing.firstIndex(where: { $0.id == submission.requestID }),
      case .submitting = state.outgoing[index].phase
    else { return }
    state.outgoing[index].phase = .rejected(files)
    state.outgoing[index].attachmentIssue = issue
    state.unconfirmed = nil
    retain()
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

  func upload(_ selections: [AttachmentSelection]) {
    guard !selections.isEmpty, !working, unconfirmed == nil else { return }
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
    perform {
      defer {
        if !Task.isCancelled {
          self.finishUploads()
        }
      }
      for (selection, item) in zip(selections, batch) {
        try Task.checkCancellation()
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
          throw ClientFailure.sessionExpired
        } catch {
          try Task.checkCancellation()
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
    let captureID = snapshot.capture.conversationID
    let conversationID =
      uploads.compactMap { $0.receipt?.conversationID }.first
      ?? (captureID.isEmpty ? nil : captureID)
    let target = current?.capture.conversationID ?? ""
    guard target.isEmpty || target == conversationID else { throw UploadIssue.reselect }
    return try await active.uploadChatFile(
      url, name: info.name, size: size, snapshot: snapshot, conversationID: conversationID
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
    guard !working, unconfirmed == nil else { return }
    uploads.removeAll { $0.id == upload.id }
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
    queuedObservations.removeAll()
    lastAcknowledgement = nil
    readAcknowledgementVersion += 1
    readAcknowledgement?.cancel()
    readAcknowledgement = nil
    statusAvailable = false
    statusRecovery = WorkStatusRecovery()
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

  func editRejected(_ item: OutgoingMessage) {
    guard case .rejected(let files) = item.phase, draft.isEmpty, uploads.isEmpty, !working else {
      return
    }
    state.outgoing.removeAll { $0.id == item.id }
    state.draft = item.text
    state.uploads = files
    selectionIssue = item.attachmentIssue
    if item.attachmentIssue == .reselect {
      state.uploads.invalidateReceipts()
    }
    operationError = nil
    retain()
  }

  private func retain() {
    if !lostAccess, session.isCurrent(active) { session.reads[scope] = state }
  }
}
