import CryptoKit
import Foundation
import GRPCCore
import Observation
import UIKit
import UserNotifications

@MainActor
final class PushAppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
  let push = IOSPush()

  func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication
      .LaunchOptionsKey: Any]? = nil
  ) -> Bool {
    let center = UNUserNotificationCenter.current()
    center.delegate = self
    let reply = UNTextInputNotificationAction(
      identifier: IOSPush.replyID, title: String(localized: "Reply"),
      options: [.authenticationRequired], textInputButtonTitle: String(localized: "Send"),
      textInputPlaceholder: String(localized: "Message"))
    center.setNotificationCategories([
      UNNotificationCategory(
        identifier: "chapchoo.message", actions: [reply], intentIdentifiers: [], options: [])
    ])
    return true
  }

  func application(
    _ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data
  ) {
    push.token = token
  }

  func application(
    _ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: any Error
  ) {
    push.registrationFailed()
  }

  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification
  ) async -> UNNotificationPresentationOptions {
    let envelope = ProtectedNotification(userInfo: notification.request.content.userInfo)
    return await push.isRead(envelope) ? [] : [.banner, .list, .sound]
  }

  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
  ) async {
    guard response.actionIdentifier != UNNotificationDismissActionIdentifier,
      let envelope = ProtectedNotification(userInfo: response.notification.request.content.userInfo)
    else { return }
    let reply =
      response.actionIdentifier == IOSPush.replyID
      ? (response as? UNTextInputNotificationResponse)?.userText : nil
    await push.open(envelope, reply: reply)
  }
}

@MainActor
@Observable
final class IOSPush {
  typealias Choice = Chapchoo_Conversations_NotificationDeliveryChoice

  nonisolated static let replyID = "chapchoo.reply"
  var token: Data?
  private var route: Choice?
  var hasRoute: Bool { route != nil }
  private(set) var authorization = UNAuthorizationStatus.notDetermined
  private(set) var error: String?
  private(set) var binding: Binding?
  private(set) var intent: Intent?
  private(set) var changing = false

  private var bindings: [Binding] = []
  private var declined: Set<SessionScope> = []
  private let defaults = UserDefaults.standard
  private var prompted = false
  private var activeScope: SessionScope?
  private var replyConnection: ActiveClient?
  private var reading: ReadEvidence?

  struct Intent: Sendable, Identifiable {
    let id = UUID()
    let scope: SessionScope
    let notification: VerifiedNotification
    let reply: PendingNotificationReply?

    // A reply owns its intent until the send completes, even if the row appears first.
    var finishesOnVisibility: Bool { notification.kind == .message && reply == nil }
  }

  private struct ReadEvidence {
    let scope: SessionScope
    let conversation: String
    let orders: ClosedRange<Int64>
    let expires: ContinuousClock.Instant
  }

  struct Binding: Codable {
    let scope: SessionScope
    let choiceID: String
    let installation: String
    let registrationID: String
    let generation: Int64
    let keyID: String
    let deviceTokenHash: Data
    let senderKey: Data
    let renewedAt: Date?

    var registration: Chapchoo_Conversations_NotificationRegistration {
      var value = Chapchoo_Conversations_NotificationRegistration()
      value.id = registrationID
      value.generation = generation
      return value
    }

    static func current(in scope: SessionScope, from bindings: [Self]) -> Self? {
      bindings.last { $0.scope == scope }
    }

    func recording(in bindings: [Self]) -> [Self] {
      // Delivered alerts still use the recipient key for their original generation.
      bindings.filter { $0.keyID != keyID } + [self]
    }
  }

  init() {
    if let data = defaults.data(forKey: "chapchoo.push-bindings"),
      let saved = try? JSONDecoder().decode([Binding].self, from: data)
    {
      bindings = saved
    }
    if let data = defaults.data(forKey: "chapchoo.push-declined"),
      let saved = try? JSONDecoder().decode(Set<SessionScope>.self, from: data)
    {
      declined = saved
    }
  }

  static func deliveryRoute(
    origin: String?, destination: VerifiedServer, choices: [Choice]
  ) throws -> Choice? {
    guard let origin, !origin.isEmpty else { return nil }
    let publisher = try ServerAddress(origin, originOnly: true)
    guard !publisher.isLocalHTTP else { throw ClientFailure.invalidAddress }
    if destination.mac == nil, destination.address == publisher.url,
      let direct = choices.first(where: { $0.transport == .apns })
    {
      return direct
    }
    return try choices.first { choice in
      guard choice.transport == .forwarder else { return false }
      let advertised = try ServerAddress(choice.enrollmentOrigin, originOnly: true)
      return advertised == publisher
    }
  }

  func refresh(_ active: ActiveClient) async {
    activeScope = active.scope
    replyConnection = active
    binding = Binding.current(in: active.scope, from: bindings)
    route = nil
    error = nil
    do {
      let advertised = try await active.pushChoices()
      try Task.checkCancellation()
      guard activeScope == active.scope else { return }
      route = try Self.deliveryRoute(
        origin: Bundle.main.object(forInfoDictionaryKey: "ChapchooPushOrigin") as? String,
        destination: active.scope.destination, choices: advertised)
      if route != nil, !declined.contains(active.scope) {
        await requestAuthorization(explicit: false)
      }
    } catch ClientFailure.sessionExpired {
      error = String(localized: "Reconnect to change notifications.")
    } catch let failure as RPCError where failure.code == .unimplemented {
      return
    } catch is CancellationError {
      return
    } catch {
      if activeScope == active.scope { self.error = ClientModel.message(error) }
    }
  }

  private func requestAuthorization(explicit: Bool) async {
    let center = UNUserNotificationCenter.current()
    authorization = await center.notificationSettings().authorizationStatus
    if authorization == .notDetermined, !prompted || explicit {
      prompted = true
      do {
        _ = try await center.requestAuthorization(options: [.alert, .sound, .badge])
      } catch {
        self.error = String(localized: "Could not change notification permission.")
      }
      authorization = await center.notificationSettings().authorizationStatus
    }
    if authorization == .authorized || authorization == .provisional || authorization == .ephemeral
    {
      UIApplication.shared.registerForRemoteNotifications()
    } else if explicit && authorization == .denied,
      let url = URL(string: UIApplication.openNotificationSettingsURLString)
    {
      await UIApplication.shared.open(url)
    }
  }

  func enable(_ active: ActiveClient) async {
    guard activeScope == active.scope, route != nil else { return }
    do {
      try setDeclined(false, scope: active.scope)
      await requestAuthorization(explicit: true)
      await reconcileToken(active)
    } catch {
      self.error = ClientModel.message(error)
    }
  }

  func registrationFailed() {
    error = String(localized: "Could not register this device for notifications.")
  }

  func reconcileToken(_ active: ActiveClient) async {
    guard !changing, activeScope == active.scope, !declined.contains(active.scope),
      authorization == .authorized || authorization == .provisional || authorization == .ephemeral,
      let choice = route, let token
    else { return }
    if let binding {
      let renewal = binding.renewedAt?.addingTimeInterval(60 * 24 * 60 * 60) ?? .distantPast
      guard
        binding.choiceID != choice.id || binding.deviceTokenHash != Data(SHA256.hash(data: token))
          || binding.senderKey != choice.senderKey || renewal <= .now
      else { return }
    }
    changing = true
    error = nil
    defer { changing = false }
    do {
      let previous = Binding.current(in: active.scope, from: bindings)
      var installation = previous?.installation ?? UUID().uuidString
      let key = P256.KeyAgreement.PrivateKey()
      let keyID = PushRecipientKeys.identifier(for: key.publicKey)
      let registration: Chapchoo_Conversations_NotificationRegistration
      do {
        registration = try await active.bindPush(
          choice, installation: installation, token: token,
          recipientKey: key.publicKey.x963Representation, previous: previous?.registration)
      } catch let error as RPCError where error.code == .notFound && previous != nil {
        guard activeScope == active.scope else { return }
        installation = UUID().uuidString
        registration = try await active.bindPush(
          choice, installation: installation, token: token,
          recipientKey: key.publicKey.x963Representation, previous: nil)
      }
      let record = Binding(
        scope: active.scope, choiceID: choice.id, installation: installation,
        registrationID: registration.id, generation: registration.generation, keyID: keyID,
        deviceTokenHash: Data(SHA256.hash(data: token)), senderKey: choice.senderKey,
        renewedAt: .now)
      try PushKeychain.save(
        PushRecipientKeys(
          keyID: keyID, privateKey: key.rawRepresentation, senderKey: choice.senderKey,
          registrationID: registration.id, generation: registration.generation))
      if let previous { try PushKeychain.retirePreview(previous.keyID) }
      try save(record)
      try setDeclined(false, scope: active.scope)
    } catch {
      if activeScope == active.scope { self.error = ClientModel.message(error) }
    }
  }

  func unbind(_ active: ActiveClient) async {
    guard !changing, let binding, binding.scope == active.scope else { return }
    changing = true
    defer { changing = false }
    do {
      try await active.removePush(binding.registration)
      try setDeclined(true, scope: active.scope)
      try forget(active.scope)
    } catch {
      self.error = ClientModel.message(error)
    }
  }

  private func setDeclined(_ value: Bool, scope: SessionScope) throws {
    if value { declined.insert(scope) } else { declined.remove(scope) }
    defaults.set(try JSONEncoder().encode(declined), forKey: "chapchoo.push-declined")
  }

  func retire(_ scope: SessionScope) throws {
    try forget(scope)
    try setDeclined(false, scope: scope)
    try PendingNotificationReply.remove(in: scope)
  }

  func registration(in scope: SessionScope) -> Chapchoo_Conversations_NotificationRegistration? {
    Binding.current(in: scope, from: bindings)?.registration
  }

  private func forget(_ scope: SessionScope) throws {
    let removedKeys = Set(bindings.filter { $0.scope == scope }.map(\.keyID))
    for retired in bindings where retired.scope == scope {
      try PushKeychain.remove(retired.keyID)
    }
    bindings.removeAll { $0.scope == scope }
    if activeScope == scope {
      self.binding = nil
      replyConnection = nil
      intent = nil
      reading = nil
    }
    defaults.set(try JSONEncoder().encode(bindings), forKey: "chapchoo.push-bindings")
    if !removedKeys.isEmpty {
      Task { await removeDelivered { removedKeys.contains($0.keyID) } }
    }
  }

  private func save(_ next: Binding) throws {
    let updated = next.recording(in: bindings)
    defaults.set(try JSONEncoder().encode(updated), forKey: "chapchoo.push-bindings")
    bindings = updated
    if activeScope == next.scope { binding = next }
  }

  private func verified(_ envelope: ProtectedNotification) throws -> (Binding, VerifiedNotification)
  {
    guard let matched = bindings.first(where: { $0.keyID == envelope.keyID }),
      let keys = try PushKeychain.load(envelope.keyID)
    else { throw NotificationProtectionError.invalidEnvelope }
    return (matched, try envelope.open(keys))
  }

  func open(_ envelope: ProtectedNotification, reply: String?) async {
    do {
      let (binding, message) = try verified(envelope)
      if let reply, message.kind == .message, PreparedInput.acceptsText(reply) {
        let pending = try PendingNotificationReply.save(
          reply, scope: binding.scope, notification: message)
        if let active = replyConnection, active.scope == binding.scope,
          active.workspace.id == message.teamId
        {
          await deliver(pending, message: message, active: active)
        } else {
          intent = Intent(scope: binding.scope, notification: message, reply: pending)
        }
      } else {
        intent = Intent(scope: binding.scope, notification: message, reply: nil)
      }
    } catch {
      self.error = String(localized: "This notification is no longer available.")
    }
  }

  private func deliver(
    _ pending: PendingNotificationReply, message: VerifiedNotification, active: ActiveClient
  ) async {
    do {
      let (_, snapshot, _) = try await active.notificationTarget(message)
      try Task.checkCancellation()
      guard replyConnection?.connection === active.connection,
        let attempt = try pending.claimForDelivery(
          snapshotID: snapshot.capture.hasSnapshotID ? snapshot.capture.snapshotID : nil)
      else { return }
      _ = try await active.sendSavedReply(attempt.draft, snapshot: snapshot)
      try attempt.remove()
    } catch {
      self.error = String(localized: "Check the saved reply before sending it again.")
    }
  }

  func retryOpen(_ id: UUID) {
    guard let current = intent, current.id == id, current.reply == nil else { return }
    intent = Intent(scope: current.scope, notification: current.notification, reply: nil)
  }

  func finish(_ id: UUID) {
    if intent?.id == id { intent = nil }
  }

  func unavailable(_ intent: Intent) {
    finish(intent.id)
    error = String(localized: "This notification is no longer available.")
  }

  func noteRead(
    _ scope: SessionScope, conversation: String, orders: ClosedRange<Int64>, through: Int64
  ) {
    reading = ReadEvidence(
      scope: scope, conversation: conversation, orders: orders,
      expires: .now.advanced(by: .seconds(5)))
    Task {
      await removeDelivered {
        guard let (binding, message) = try? verified($0), binding.scope == scope,
          message.kind == .message, message.conversationId == conversation,
          let order = message.receiptOrder
        else { return false }
        return order <= through || orders.contains(order)
      }
    }
  }

  func removeMutedAlerts(_ scope: SessionScope, agent: String) async {
    await removeDelivered {
      guard let (binding, message) = try? verified($0) else { return false }
      return binding.scope == scope && message.agentId == agent
    }
  }

  private func removeDelivered(matching: (ProtectedNotification) -> Bool) async {
    let center = UNUserNotificationCenter.current()
    let identifiers = await center.deliveredNotifications().compactMap { notification -> String? in
      guard let envelope = ProtectedNotification(userInfo: notification.request.content.userInfo),
        matching(envelope)
      else { return nil }
      return notification.request.identifier
    }
    if !identifiers.isEmpty {
      center.removeDeliveredNotifications(withIdentifiers: identifiers)
    }
  }

  func isRead(_ envelope: ProtectedNotification?) -> Bool {
    guard let envelope, let reading, reading.expires > .now,
      let (binding, message) = try? verified(envelope), message.kind == .message,
      let order = message.receiptOrder
    else { return false }
    return reading.scope == binding.scope && reading.conversation == message.conversationId
      && reading.orders.contains(order)
  }
}
