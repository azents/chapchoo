import Foundation
import GRPCCore
import PhotosUI
import QuickLook
import SwiftUI
import UIKit

struct ChatUpload: Identifiable, Sendable {
  let id: String
  let name: String
  let conversationID: String
}

struct ChatOriginal: Identifiable, Sendable {
  let id = UUID()
  let url: URL
  let mediaType: String
  var isImage: Bool { mediaType.hasPrefix("image/") }

  func remove() {
    do { try FileManager.default.removeItem(at: url.deletingLastPathComponent()) } catch {
      // The file is disposable and kept only in the application's temporary directory.
    }
  }
}

extension ActiveClient {
  private static var fileTransferDeadline: CallOptions {
    var options = CallOptions.defaults
    options.timeout = .seconds(120)
    return options
  }

  func uploadChatFile(
    _ url: URL, name: String, snapshot: ChatSnapshot, conversationID: String?,
    progress: @escaping @Sendable (Int) async -> Void
  ) async throws -> ChatUpload {
    guard snapshot.canUpload else { throw ClientFailure.unavailable }
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    let attributes = try url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
    guard attributes.isRegularFile == true, let size = attributes.fileSize, size >= 0,
      size <= 25 * 1024 * 1024
    else { throw ClientFailure.invalidResponse }
    return try await connection.call(credential) { rpc, headers in
      let api = Chapchoo_Conversations_ChatAttachmentUpload.Client(wrapping: rpc)
      let response: Chapchoo_Conversations_ChatUploadReceipt = try await api.upload(
        metadata: headers, options: Self.fileTransferDeadline
      ) { writer in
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
      return ChatUpload(id: response.uploadID, name: name, conversationID: response.conversationID)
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
          return ChatOriginal(url: path, mediaType: mediaType)
        } catch {
          try? FileManager.default.removeItem(at: folder)
          throw error
        }
      }
    }
  }
}

struct ChatOriginalView: View {
  let original: ChatOriginal
  @Environment(\.dismiss) private var dismiss

  var body: some View {
    NavigationStack {
      Group {
        if original.isImage, let image = UIImage(contentsOfFile: original.url.path()) {
          ZoomableOriginal(image: image)
        } else {
          OriginalQuickLook(url: original.url)
        }
      }
      .chapchooCanvas()
      .navigationTitle(original.url.lastPathComponent)
      .navigationBarTitleDisplayMode(.inline)
      .toolbar { Button("Done") { dismiss() } }
    }
    .chapchooSheet()
    .onDisappear { original.remove() }
  }
}

private struct ZoomableOriginal: UIViewRepresentable {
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

private struct OriginalQuickLook: UIViewControllerRepresentable {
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
