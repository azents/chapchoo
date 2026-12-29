import UserNotifications

final class NotificationService: UNNotificationServiceExtension {
  override func didReceive(
    _ request: UNNotificationRequest,
    withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
  ) {
    guard let envelope = ProtectedNotification(userInfo: request.content.userInfo),
      let keys = try? PushKeychain.load(envelope.keyID),
      keys.allowsPreview,
      let message = try? envelope.open(keys),
      message.stillDeliverable,
      let content = request.content.mutableCopy() as? UNMutableNotificationContent
    else {
      contentHandler(request.content)
      return
    }
    if message.kind == .message {
      if !message.title.isEmpty { content.title = message.title }
      if let preview = message.preview, !preview.isEmpty { content.body = preview }
      content.categoryIdentifier = "chapchoo.message"
    }
    contentHandler(content)
  }
}
