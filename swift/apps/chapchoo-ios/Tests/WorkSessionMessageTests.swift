import Foundation
import SwiftUI
import Testing

@testable import Chapchoo

@Test @MainActor
func workSessionTranscriptRendersAssignmentOwnerAndTruncatedReply() throws {
  let prefix =
    Data(
      #"""
      {"type":"text","text":"First "}
      {"type":"text","text":"line\n
      """#.utf8) + Data([92])
  #expect(workSessionMessage(prefix, truncated: true) == "First line\n")
  #expect(workSessionMessage(prefix, truncated: false) == "First ")

  let scalar = Data(#"{"type":"text","text":"Test "#.utf8) + Data([0xED, 0x95])
  #expect(workSessionMessage(scalar, truncated: true) == "Test ")

  let other = Data(#"{"type":"resource","text":"Internal"#.utf8)
  #expect(workSessionMessage(other, truncated: true).isEmpty)

  let agent = try ClientAgent(
    .with {
      $0.id = "fixture"
      $0.name = "Chapchoo"
      $0.profileImageAssetKey = "01-retriever"
    })
  let rows: [Chapchoo_Computers_WorkSessionTimelineItem] = [
    .with {
      $0.kind = "ASSIGNMENT"
      $0.instructionText = "Check the cover."
    },
    .with {
      $0.kind = "OWNER"
      $0.instructionText = "Keep the headline."
    },
    .with {
      $0.kind = "ASSISTANT"
      $0.fields = [
        .with {
          $0.name = "CONTENT"
          $0.body = Data(
            #"{"type":"text","text":"I checked the cover. The headline is intact."#.utf8)
          $0.totalBytes = Int64($0.body.count + 50)
        }
      ]
    },
  ]

  let transcript = VStack(alignment: .leading, spacing: ChapchooMetrics.mediumSpacing) {
    ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
      WorkSessionEvent(item: row, agent: agent, expandedFields: [:], loading: false, failed: false)
      {}
    }
  }
  .padding(ChapchooTheme.contentPadding)
  .foregroundStyle(ChapchooTheme.ink)
  .frame(width: 390)
  .background(ChapchooTheme.canvas)
  .environment(\.colorScheme, .light)
  let renderer = ImageRenderer(content: transcript)
  renderer.scale = 3
  let rendered = try #require(renderer.uiImage)
  #expect(rendered.size.width == 390)
  let png = try #require(rendered.pngData())
  Attachment.record(png, named: "Work-session-transcript-ios.png")
}
