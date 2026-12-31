import Foundation
import GRPCCore
import ImageIO
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct AttachmentInfo: Sendable {
  let name: String
  var size: Int?
  var thumbnail: Data?

  var fileType: String {
    let ext = (name as NSString).pathExtension
    guard (1...10).contains(ext.count),
      ext.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber) })
    else { return "" }
    return ext.uppercased()
  }

  var details: String {
    var parts = [fileType]
    if let size {
      let scale = size >= 1_000_000 ? 1_000_000 : (size >= 1000 ? 1000 : 1)
      let unit = scale == 1 ? "B" : (scale == 1000 ? "KB" : "MB")
      let value = Double(size) / Double(scale)
      parts.append(value.formatted(.number.precision(.fractionLength(0...1))) + " " + unit)
    }
    return parts.filter { !$0.isEmpty }.joined(separator: " · ")
  }

  static func read(_ url: URL, name: String) async throws -> Self {
    let attributes = try url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
    guard attributes.isRegularFile == true, let size = attributes.fileSize, size >= 0 else {
      throw UploadIssue.failed
    }
    guard size <= ChatUpload.byteLimit else { throw UploadIssue.tooLarge }
    return Self(name: name, size: size, thumbnail: thumbnail(url))
  }

  private static func thumbnail(_ url: URL) -> Data? {
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
      let type = CGImageSourceGetType(source),
      [UTType.png, .jpeg, .gif, .webP, .heic, .heif].contains(where: {
        $0.identifier == type as String
      })
    else { return nil }
    let options: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceThumbnailMaxPixelSize: 96,
    ]
    guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    else { return nil }
    let data = NSMutableData()
    guard
      let output = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil)
    else { return nil }
    CGImageDestinationAddImage(output, image, nil)
    return CGImageDestinationFinalize(output) ? data as Data : nil
  }
}

enum UploadIssue: Error, Equatable {
  case failed, tooLarge, totalSize, count, reselect, unavailable

  static func reason(_ error: any Error) -> Self? {
    if let issue = error as? Self { return issue }
    guard let rpc = error as? RPCError else { return nil }
    for value in rpc.metadata[stringValues: "chapchoo-domain-reason"] {
      switch value {
      case "DOMAIN_REASON_ATTACHMENT_FILE_BYTES": return .tooLarge
      case "DOMAIN_REASON_ATTACHMENT_MESSAGE_BYTES": return .totalSize
      case "DOMAIN_REASON_ATTACHMENT_COUNT": return .count
      case "DOMAIN_REASON_ATTACHMENT_RESELECTION_REQUIRED": return .reselect
      default: continue
      }
    }
    return nil
  }

  var message: LocalizedStringKey {
    switch self {
    case .failed: "Upload failed. Remove the failed files and select them again."
    case .tooLarge: "This file is too large. Choose a smaller file."
    case .totalSize: "Attachments exceed the message size limit. Remove some files."
    case .count: "Too many attachments. Select fewer files."
    case .reselect: "Remove the attachments and select them again."
    case .unavailable: "Attachments are unavailable. Remove them to send your message."
    }
  }
}

struct ChatUpload: Identifiable, Sendable {
  static let selectionLimit = 16
  static let byteLimit = 25 * 1024 * 1024

  enum Phase: Sendable {
    case waiting
    case uploading(Int)
    case ready(ChatUploadReceipt)
    case failed(UploadIssue)
  }

  let id = UUID()
  var info: AttachmentInfo
  var phase: Phase = .waiting
  var pinned: StoredChatFile?

  var receipt: ChatUploadReceipt? {
    if case .ready(let receipt) = phase { return receipt }
    return nil
  }

  var issue: UploadIssue? {
    if case .failed(let issue) = phase { return issue }
    return nil
  }

  mutating func interrupt() {
    switch phase {
    case .waiting, .uploading: phase = .failed(.failed)
    case .ready, .failed: break
    }
  }
}

extension Array where Element == ChatUpload {
  mutating func invalidateReceipts() {
    for index in indices { self[index].phase = .failed(.reselect) }
  }

  var readyIDs: [String]? {
    let ids = compactMap { $0.receipt?.id }
    return ids.count == count ? ids : nil
  }

  var uploadIssue: UploadIssue? {
    lazy.compactMap(\.issue).first
  }
}

struct UploadProgress {
  let total: Int
  let completed: Int
  let fraction: Double

  init(_ batch: ArraySlice<ChatUpload>) {
    total = batch.count
    var ready = 0
    var percent = 0
    for file in batch {
      switch file.phase {
      case .ready: ready += 1
      case .uploading(let value): percent += value
      case .waiting, .failed: break
      }
    }
    completed = ready
    fraction = (Double(ready) + Double(percent) / 100) / Double(max(1, total))
  }
}

enum AttachmentSelection: Sendable {
  case file(URL)
  case photo(PhotosPickerItem)
  case pasted(PastedFile)

  var name: String {
    switch self {
    case .pasted(let file): file.name
    case .file(let url): url.lastPathComponent
    case .photo(let item):
      "Photo." + (item.supportedContentTypes.first?.preferredFilenameExtension ?? "image")
    }
  }

  func withFile<T: Sendable>(_ body: @Sendable (URL) async throws -> T) async throws -> T {
    switch self {
    case .pasted(let file): return try await file.withFile(body)
    case .file(let url):
      let scoped = url.startAccessingSecurityScopedResource()
      defer { if scoped { url.stopAccessingSecurityScopedResource() } }
      return try await body(url)
    case .photo(let item):
      guard let data = try await item.loadTransferable(type: Data.self) else {
        throw UploadIssue.failed
      }
      try Task.checkCancellation()
      guard data.count <= ChatUpload.byteLimit else { throw UploadIssue.tooLarge }
      let path = URL.temporaryDirectory.appending(path: UUID().uuidString)
      try data.write(to: path, options: [.atomic, .completeFileProtection])
      defer { try? FileManager.default.removeItem(at: path) }
      return try await body(path)
    }
  }
}
