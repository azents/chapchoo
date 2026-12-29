import Foundation
import Testing
import WebKit

@testable import Chapchoo

@MainActor
@Test func previewStartsBeforeReadAndRecoversFromFailure() async throws {
  var item = Chapchoo_Conversations_MessageAttachment()
  item.id = "one"
  item.displayName = "one.webm"
  let first = ChatAttachment(item)
  item.id = "two"
  let second = ChatAttachment(item)
  var reads = 0
  let preview = try #require(
    AttachmentPreview(files: [first, second], selected: first) { _ in
      reads += 1
      throw ClientFailure.unavailable
    })
  #expect(reads == 0)
  guard case .loading = preview.phase else {
    Issue.record("Expected loading")
    return
  }
  await preview.load()
  guard case .failed = preview.phase else {
    Issue.record("Expected failure")
    return
  }
  preview.move(1)
  #expect(preview.file == second)
  await preview.load()
  #expect(reads == 2)
}

@MainActor
@Test func webMPlayerLoadsLocalVideo() async throws {
  let directory = URL.temporaryDirectory.appending(
    path: UUID().uuidString, directoryHint: .isDirectory)
  try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
  defer { try? FileManager.default.removeItem(at: directory) }
  let url = directory.appending(path: "video #1 & 'clip'.WEBM")
  // One black VP9 frame, 32 by 32 pixels.
  let encoded = """
    GkXfo59ChoEBQveBAULygQRC84EIQoKEd2VibUKHgQRChYECGFOAZwEAAAAAAAHMEU2bdLlNu4tTq4QV
    SalmU6yBbk27i1OrhBZUrmtTrIGTTbuLU6uEH0O2dVOsgdRNu4xTq4QcU7trU6yCAbrsrgAAAAAAAAAA
    AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAVSalmoCrXsYMPQkBEiYQ/gAAATYCG
    Q2hyb21lV0GGQ2hyb21lFlSua7yuuteBAXPFh160SDCNKSiDgQFV7oEBhoVWX1ZQOeCdsIEguoEgU8CB
    AVWwkFWxgQFVuYECVbqBDVW7gQEfQ7Z1AQAAAAAAANrngQCgQNSh5IEAAACCSYNCUAHwAfYGOCQcGDoA
    ACBAACLb//+3RgPmOqREhPvy9WwukaLs09fJJnVnYs85a1Dx7LwJphxz//8TIte07xnp2OylXylO52XG
    /3sdOFAWyGWESfL2Ikz9LgxgAAB1oeum6e6BAaXkgkmDQgAB8AH2BjgkHBg6AAAgQAAnv///bb1WZA/g
    BJFE6okJMnEOY0gR4zaRwP/YHHtFLXOBkjKCtosC///xIEidmzqq8NZlbM88toro6aGvvjmsGDJColB3
    OFbFN4o7oUQAABxTu2uNu4uzgQC3hveBAfGB1A==
    """
  let data = try #require(Data(base64Encoded: encoded, options: .ignoreUnknownCharacters))
  try data.write(to: url)
  let page = try BrowserMoviePlayer.page(for: url)
  let config = WKWebViewConfiguration()
  config.allowsInlineMediaPlayback = true
  config.websiteDataStore = .nonPersistent()
  let view = WKWebView(frame: CGRect(x: 0, y: 0, width: 320, height: 320), configuration: config)
  let scene = try #require(
    UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
  let window = UIWindow(windowScene: scene)
  window.rootViewController = UIViewController()
  window.rootViewController?.view.addSubview(view)
  window.isHidden = false
  defer { window.isHidden = true }
  view.loadFileURL(page, allowingReadAccessTo: directory)
  for _ in 0..<100 {
    try await Task.sleep(for: .milliseconds(100))
    let width = try await view.evaluateJavaScript(
      "document.querySelector('video')?.videoWidth ?? 0")
    if width as? Int == 32 { return }
  }
  Issue.record("WebKit did not load the local WebM frame")
}
