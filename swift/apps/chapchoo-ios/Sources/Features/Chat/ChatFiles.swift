import Foundation
import GRPCCore
import PhotosUI
import QuickLook
import SwiftUI
import UIKit

struct ChatUploadReceipt: Sendable {
  let id: String
  let conversationID: String
}

struct ChatOriginal: Identifiable, Sendable {
  let id = UUID()
  let url: URL
  let mediaType: String
  let bytes: Int
  var isImage: Bool { mediaType.hasPrefix("image/") }

  func remove() {
    do { try FileManager.default.removeItem(at: url.deletingLastPathComponent()) } catch {
      // The file is disposable and kept only in the application's temporary directory.
    }
  }
}

extension ActiveClient {
  private static let fileTransferSeconds = 120.0

  private static var fileTransferDeadline: CallOptions {
    var options = CallOptions.defaults
    options.timeout = .seconds(fileTransferSeconds)
    return options
  }

  static func chatUploadDeadline(expiresAt: Date?, now: Date = Date()) throws -> CallOptions {
    guard let expiresAt else { return fileTransferDeadline }
    let remaining = expiresAt.timeIntervalSince(now)
    guard remaining > 0 else { throw ClientFailure.unavailable }
    var options = fileTransferDeadline
    options.timeout = .seconds(min(fileTransferSeconds, remaining))
    return options
  }

  func uploadChatFile(
    _ url: URL, name: String, size: Int, snapshot: ChatSnapshot, conversationID: String?,
    expiresAt: Date? = nil,
    progress: @escaping @Sendable (Int) async -> Void
  ) async throws -> ChatUploadReceipt {
    guard snapshot.canUpload else { throw ClientFailure.unavailable }
    try Task.checkCancellation()
    return try await connection.call(credential) { rpc, headers in
      try Task.checkCancellation()
      let api = Chapchoo_Conversations_ChatAttachmentUpload.Client(wrapping: rpc)
      let options = try Self.chatUploadDeadline(expiresAt: expiresAt)
      let response: Chapchoo_Conversations_ChatUploadReceipt = try await api.upload(
        metadata: headers, options: options
      ) { writer in
        try Task.checkCancellation()
        var header = Chapchoo_Conversations_ChatUploadHeader()
        header.agentID = snapshot.record.agent.id
        header.conversationID = conversationID ?? snapshot.capture.conversationID
        header.displayName = name
        header.declaredBytes = UInt64(size)
        var frame = Chapchoo_Conversations_ChatUploadFrame()
        frame.part = .header(header)
        try await writer.write(frame)
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var total = 0
        var lastPercent = 0
        while let bytes = try handle.read(upToCount: 32_768), !bytes.isEmpty {
          try Task.checkCancellation()
          total += bytes.count
          guard total <= size else { throw ClientFailure.invalidResponse }
          frame.part = .content(bytes)
          try await writer.write(frame)
          let percent = min(total * 100 / max(size, 1), 99)
          if percent != lastPercent {
            await progress(percent)
            lastPercent = percent
          }
        }
        guard total == size else { throw ClientFailure.invalidResponse }
        frame.part = .complete(.init())
        try await writer.write(frame)
      }
      guard !response.uploadID.isEmpty, !response.conversationID.isEmpty,
        conversationID == nil || conversationID == response.conversationID
      else { throw ClientFailure.invalidResponse }
      return ChatUploadReceipt(id: response.uploadID, conversationID: response.conversationID)
    }
  }

  func chatPreview(
    _ attachment: ChatAttachment, message: ChatMessage, agent: ClientAgent, conversationID: String
  ) async throws -> Data? {
    try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Conversations_ChatPreviewRequest()
      request.scope.agentID = agent.id
      request.scope.conversationID = conversationID
      request.attachmentID = attachment.id
      request.messageID = message.id
      let preview: Chapchoo_Conversations_ChatPreview =
        try await Chapchoo_Conversations_ChatAttachmentUpload.Client(wrapping: rpc)
        .readPreview(request, metadata: headers, options: VerifiedConnection.deadline)
      return preview.confirmedMissing || preview.png.isEmpty ? nil : preview.png
    }
  }

  func chatOriginal(
    _ attachment: ChatAttachment, message: ChatMessage, agent: ClientAgent, conversationID: String
  ) async throws -> ChatOriginal {
    try await connection.call(credential) { rpc, headers in
      var request = Chapchoo_Conversations_ChatOriginalRequest()
      request.scope.agentID = agent.id
      request.scope.conversationID = conversationID
      request.messageID = message.id
      request.attachmentID = attachment.id
      let api = Chapchoo_Conversations_ChatAttachmentUpload.Client(wrapping: rpc)
      return try await api.readOriginal(
        request, metadata: headers, options: Self.fileTransferDeadline
      ) { response in
        let folder = URL.temporaryDirectory.appending(
          path: UUID().uuidString, directoryHint: .isDirectory)
        let component = URL(fileURLWithPath: attachment.name).lastPathComponent
        let filename = ["", ".", "..", "/"].contains(component) ? "Attachment" : component
        let path = folder.appending(path: filename, directoryHint: .notDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        do {
          // Create a private temporary file before accepting bytes from the stream.
          try Data().write(to: path, options: .completeFileProtection)
          let handle = try FileHandle(forWritingTo: path)
          defer { try? handle.close() }
          var offset: UInt64 = 0
          var size: UInt64?
          var mediaType = ""
          for try await frame in response.messages {
            try Task.checkCancellation()
            guard !frame.confirmedMissing, frame.offset == offset,
              frame.sizeBytes <= 25 * 1024 * 1024,
              size == nil || frame.sizeBytes == size,
              offset + UInt64(frame.content.count) <= frame.sizeBytes
            else { throw ClientFailure.invalidResponse }
            size = frame.sizeBytes
            if !frame.rasterContentType.isEmpty { mediaType = frame.rasterContentType }
            try handle.write(contentsOf: frame.content)
            offset += UInt64(frame.content.count)
          }
          guard let size, size == offset else { throw ClientFailure.invalidResponse }
          try handle.close()
          return ChatOriginal(url: path, mediaType: mediaType, bytes: Int(size))
        } catch {
          try? FileManager.default.removeItem(at: folder)
          throw error
        }
      }
    }
  }
}

struct ZoomableOriginal: UIViewRepresentable {
  let image: UIImage

  func makeCoordinator() -> Coordinator { Coordinator() }

  func makeUIView(context: Context) -> UIScrollView {
    let scroll = UIScrollView()
    scroll.minimumZoomScale = 1
    scroll.maximumZoomScale = 6
    scroll.delegate = context.coordinator
    let imageView = context.coordinator.image
    imageView.image = image
    imageView.contentMode = .scaleAspectFit
    imageView.translatesAutoresizingMaskIntoConstraints = false
    scroll.addSubview(imageView)
    NSLayoutConstraint.activate([
      imageView.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
      imageView.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
      imageView.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
      imageView.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
      imageView.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor),
      imageView.heightAnchor.constraint(equalTo: scroll.frameLayoutGuide.heightAnchor),
    ])
    return scroll
  }

  func updateUIView(_: UIScrollView, context: Context) { context.coordinator.image.image = image }

  final class Coordinator: NSObject, UIScrollViewDelegate {
    let image = UIImageView()
    func viewForZooming(in _: UIScrollView) -> UIView? { image }
  }
}

struct OriginalQuickLook: UIViewControllerRepresentable {
  let url: URL

  func makeCoordinator() -> Coordinator { Coordinator(url: url) }

  func makeUIViewController(context: Context) -> QLPreviewController {
    let controller = QLPreviewController()
    controller.dataSource = context.coordinator
    return controller
  }

  func updateUIViewController(_: QLPreviewController, context _: Context) {}

  final class Coordinator: NSObject, QLPreviewControllerDataSource {
    let url: URL
    init(url: URL) { self.url = url }
    func numberOfPreviewItems(in _: QLPreviewController) -> Int { 1 }
    func previewController(_: QLPreviewController, previewItemAt _: Int) -> any QLPreviewItem {
      url as NSURL
    }
  }
}
