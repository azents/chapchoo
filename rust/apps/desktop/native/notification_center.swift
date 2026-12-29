import Foundation
import UserNotifications

private struct Alert: Decodable {
  let identifier: String
  let thread: String
  let title: String
  let preview: String?
  let message: Bool
}

private struct Removal: Decodable {
  let remove: [String]
}

private struct Action: Encodable {
  let kind: String
  var identifier: String? = nil
  var reply: String? = nil
}

private struct Copy {
  let message: String
  let permission: String
  let reply: String
  let send: String

  static var current: Self {
    switch Locale.preferredLanguages.first?.prefix(2) {
    case "ko": Self(message: "새 메시지", permission: "새 권한 요청", reply: "답장", send: "보내기")
    case "ja": Self(message: "新しいメッセージ", permission: "新しい承認リクエスト", reply: "返信", send: "送信")
    case "fr":
      Self(message: "Nouveau message", permission: "Nouvelle demande d’autorisation",
        reply: "Répondre", send: "Envoyer")
    default:
      Self(message: "New message", permission: "New permission request", reply: "Reply", send: "Send")
    }
  }
}

private final class NotificationBridge: NSObject, UNUserNotificationCenterDelegate, @unchecked Sendable {
  private static let replyID = "chapchoo.reply"
  private static let messageID = "chapchoo.message"
  private let output = NSLock()
  private let center = UNUserNotificationCenter.current()
  private let copy = Copy.current

  func run() async throws {
    center.delegate = self
    let action = UNTextInputNotificationAction(
      identifier: Self.replyID, title: copy.reply, options: [.authenticationRequired],
      textInputButtonTitle: copy.send, textInputPlaceholder: copy.reply)
    center.setNotificationCategories([
      UNNotificationCategory(
        identifier: Self.messageID, actions: [action], intentIdentifiers: [], options: [])
    ])
    let settings = await center.notificationSettings()
    var enabled = settings.authorizationStatus == .authorized
      || settings.authorizationStatus == .provisional
    if settings.authorizationStatus == .notDetermined {
      enabled = (try? await center.requestAuthorization(options: [.alert, .sound])) == true
    }
    publish(Action(kind: enabled ? "ready" : "disabled"))
    guard enabled else { return }
    for try await line in FileHandle.standardInput.bytes.lines {
      guard line.utf8.count <= 16_384 else { continue }
      let data = Data(line.utf8)
      if let removal = try? JSONDecoder().decode(Removal.self, from: data) {
        center.removePendingNotificationRequests(withIdentifiers: removal.remove)
        center.removeDeliveredNotifications(withIdentifiers: removal.remove)
      } else if let alert = try? JSONDecoder().decode(Alert.self, from: data) {
        await display(alert)
      }
    }
  }

  private func display(_ alert: Alert) async {
    let content = UNMutableNotificationContent()
    content.title = alert.title
    content.body = alert.preview ?? (alert.message ? copy.message : copy.permission)
    content.sound = .default
    content.threadIdentifier = alert.thread
    if alert.message { content.categoryIdentifier = Self.messageID }
    let request = UNNotificationRequest(identifier: alert.identifier, content: content, trigger: nil)
    try? await center.add(request)
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification
  ) async -> UNNotificationPresentationOptions {
    [.banner, .list, .sound]
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
  ) async {
    let id = response.notification.request.identifier
    switch response.actionIdentifier {
    case UNNotificationDefaultActionIdentifier:
      publish(Action(kind: "open", identifier: id))
    case Self.replyID:
      if let input = response as? UNTextInputNotificationResponse,
        !input.userText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
      {
        publish(Action(kind: "reply", identifier: id, reply: input.userText))
      }
    default: break
    }
  }

  private func publish(_ action: Action) {
    guard var bytes = try? JSONEncoder().encode(action) else { return }
    bytes.append(10)
    output.lock()
    defer { output.unlock() }
    try? FileHandle.standardOutput.write(contentsOf: bytes)
  }
}

@main
struct ChapchooNotificationCenter {
  static func main() async {
    guard Bundle.main.bundleURL.pathExtension == "app" else { return }
    try? await NotificationBridge().run()
  }
}
