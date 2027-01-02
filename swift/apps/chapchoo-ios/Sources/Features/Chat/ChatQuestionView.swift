import SwiftUI
import UIKit

struct ChatQuestionView: View {
  let question: LiveChatQuestion
  let busy: Bool
  let failure: String?
  let canRespond: Bool
  var assignment: String? = nil
  let submit: (Chapchoo_Conversations_TypedAnswer) -> Void
  @Environment(\.dismiss) private var dismiss
  @State private var selected = ""
  @State private var scalars: [String: String] = [:]
  @State private var arrays: [String: Set<String>] = [:]
  @State private var problem: String?

  var body: some View {
    NavigationStack {
      ChapchooSheetForm {
        if let assignment { Text(assignment).font(.subheadline.weight(.semibold)) }
        if let problem = problem ?? failure { Text(problem).foregroundStyle(.secondary) }
        if !canRespond { Text("This request is no longer active.").foregroundStyle(.secondary) }
        Group {
          switch question.content {
          case .permission(let permission):
            permissionForm(permission)
          case .form(let question):
            requestForm(question)
          }
        }.disabled(busy || !canRespond)
        if busy { ChapchooLoading("Submitting response…") }
      }
      .navigationTitle("Agent Request")
      .toolbar { Button("Close") { dismiss() } }
    }
  }

  @ViewBuilder private func permissionForm(_ permission: LiveChatQuestion.Permission) -> some View {
    Section {
      Text(permission.title).font(.headline)
      if let comment = permission.githubComment, comment.targetURL != nil {
        GitHubCommentDetails(comment: comment)
      } else if let description = permission.description {
        MarkdownContent(source: description)
      }
      if let command = permission.subject?.command {
        Text(command).font(.body.monospaced()).textSelection(.enabled)
      }
      if let location = permission.subject?.cwd {
        Text(location).font(.caption).textSelection(.enabled)
      }
      if let toolCall = permission.subject?.toolCall {
        if let title = toolCall.title { Text(title).font(.subheadline.weight(.medium)) }
        ForEach(Array((toolCall.content ?? []).enumerated()), id: \.offset) { _, part in
          permissionContent(part)
        }
        ForEach(Array((toolCall.locations ?? []).enumerated()), id: \.offset) { _, location in
          Text(location.line.map { "\(location.path):\($0)" } ?? location.path)
            .font(.caption).textSelection(.enabled)
        }
      }
    }
    Section {
      Picker("Permission", selection: $selected) {
        Text("Choose an action").tag("")
        ForEach(permission.options) { option in Text(option.name).tag(option.id) }
      }
      Button("Respond") { respond(.permissionOptionID(selected)) }.disabled(selected.isEmpty)
      Button("Cancel Request", role: .cancel) { respond(.permissionCancelled(.init())) }
    }
  }

  @ViewBuilder private func permissionContent(_ part: LiveChatQuestion.Permission.ContentPart)
    -> some View
  {
    switch part {
    case .text(let text):
      MarkdownContent(source: text)
    case .diff(let path, let old, let new):
      DisclosureGroup(path) {
        if let old { LabeledContent("Before") { Text(old).textSelection(.enabled) } }
        LabeledContent("After") { Text(new).textSelection(.enabled) }
      }.font(.body.monospaced())
    case .image(let bytes):
      if let image = UIImage(data: bytes) {
        Image(uiImage: image).resizable().scaledToFit()
      } else {
        Text("Image unavailable").foregroundStyle(.secondary)
      }
    case .resource(let title, let text):
      Text(title)
      if let text { Text(text).textSelection(.enabled) }
    case .unavailable:
      Text("Some request details cannot be displayed.").foregroundStyle(.secondary)
    }
  }

  @ViewBuilder private func requestForm(_ request: LiveChatQuestion.Form) -> some View {
    Section {
      Text(request.message).font(.headline)
      if let title = request.requestedSchema.title { Text(title).font(.subheadline) }
      if let description = request.requestedSchema.description {
        MarkdownContent(source: description)
      }
    }
    ForEach(request.requestedSchema.properties.keys.sorted(), id: \.self) { name in
      if let field = request.requestedSchema.properties[name] {
        Section(field.title ?? name) {
          if let description = field.description { Text(description).foregroundStyle(.secondary) }
          fieldView(name, field: field)
        }
      }
    }
    Section {
      Button("Submit") { submitForm(request.requestedSchema) }
      Button("Decline", role: .destructive) { respond(.formDecline(.init())) }
      Button("Cancel Request", role: .cancel) { respond(.formCancel(.init())) }
    }
  }

  @ViewBuilder private func fieldView(_ name: String, field: LiveChatQuestion.Property) -> some View
  {
    let value = Binding(get: { scalars[name] ?? "" }, set: { scalars[name] = $0 })
    switch field.type {
    case .boolean:
      Picker(field.title ?? name, selection: value) {
        Text("Choose").tag("")
        Text("Yes").tag("true")
        Text("No").tag("false")
      }
    case .array:
      ForEach(field.items?.choices ?? field.items?.anyOf?.map(\.value) ?? [], id: \.self) {
        option in
        let title = field.items?.anyOf?.first(where: { $0.value == option })?.label ?? option
        Toggle(
          title,
          isOn: Binding(
            get: { arrays[name]?.contains(option) == true },
            set: { selected in
              if selected {
                arrays[name, default: []].insert(option)
              } else {
                arrays[name]?.remove(option)
              }
            }
          ))
      }
    case .number, .integer:
      TextField(field.title ?? name, text: value)
        .keyboardType(.numbersAndPunctuation)
    case .string:
      if let options = field.choices ?? field.oneOf?.map(\.value) {
        Picker(field.title ?? name, selection: value) {
          Text("Choose").tag("")
          ForEach(options, id: \.self) { option in
            Text(field.oneOf?.first(where: { $0.value == option })?.label ?? option).tag(option)
          }
        }
      } else {
        TextField(field.title ?? name, text: value)
      }
    case .unsupported, nil:
      Text("This optional field is unavailable.").foregroundStyle(.secondary)
    }
  }

  private func submitForm(_ schema: LiveChatQuestion.Schema) {
    var form = Chapchoo_Conversations_FormAcceptance()
    form.content = Chapchoo_Conversations_AnswerFields()
    for name in schema.properties.keys.sorted() {
      guard let field = schema.properties[name] else { continue }
      let required = schema.required?.contains(name) == true
      switch formValue(name, field: field, required: required) {
      case .invalid:
        problem = String(localized: "Check the value for \(field.title ?? name).")
        return
      case .absent:
        continue
      case .value(let typed):
        var wire = Chapchoo_Conversations_AnswerField()
        wire.name = name
        wire.value.value = typed
        form.content.fields.append(wire)
      }
    }
    respond(.formAccept(form))
  }

  private enum FieldValue {
    case absent
    case invalid
    case value(Chapchoo_Conversations_AnswerValue.OneOf_Value)
  }

  private func formValue(_ name: String, field: LiveChatQuestion.Property, required: Bool)
    -> FieldValue
  {
    if field.type == .array {
      let values = (arrays[name] ?? []).sorted()
      if values.isEmpty && !required && arrays[name] == nil { return .absent }
      guard values.count >= (field.minItems ?? 0), values.count <= (field.maxItems ?? Int.max)
      else { return .invalid }
      var list = Chapchoo_Conversations_AnswerStrings()
      list.values = values
      return .value(.strings(list))
    }
    guard let scalar = scalars[name] else { return required ? .invalid : .absent }
    switch field.type {
    case .string:
      guard formTextFits(scalar, minimum: field.minLength, maximum: field.maxLength)
      else { return .invalid }
      if let choices = field.choices ?? field.oneOf?.map(\.value), !choices.contains(scalar) {
        return scalar.isEmpty && !required ? .absent : .invalid
      }
      return .value(.text(scalar))
    case .boolean:
      if scalar == "true" { return .value(.boolean(true)) }
      if scalar == "false" { return .value(.boolean(false)) }
    case .integer:
      if let integer = Int64(scalar), validNumber(Double(integer), field: field) {
        return .value(.integer(integer))
      }
    case .number:
      if let number = Double(scalar), validNumber(number, field: field) {
        return .value(.number(number))
      }
    case .array, .unsupported, nil:
      break
    }
    return scalar.isEmpty && !required ? .absent : .invalid
  }

  private func validNumber(_ number: Double, field: LiveChatQuestion.Property) -> Bool {
    number.isFinite && number >= (field.minimum ?? -.infinity)
      && number <= (field.maximum ?? .infinity)
  }

  private func respond(_ answer: Chapchoo_Conversations_TypedAnswer.OneOf_Answer) {
    var value = Chapchoo_Conversations_TypedAnswer()
    value.answer = answer
    problem = nil
    submit(value)
  }
}

func formTextFits(_ text: String, minimum: Int?, maximum: Int?) -> Bool {
  let length = text.unicodeScalars.count
  return length >= (minimum ?? 0) && length <= (maximum ?? Int.max)
}

struct GitHubCommentDetails: View {
  let comment: LiveChatQuestion.Permission.GitHubComment
  var showBody = true

  var body: some View {
    VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      switch comment.result {
      case .posted:
        Text("GitHub comment posted").fontWeight(.semibold)
      case .providerError:
        Text("GitHub returned a comment error").fontWeight(.semibold)
      case .verificationFailed:
        Text("Could not verify the GitHub comment").fontWeight(.semibold)
      case .authenticationRequired:
        Text("GitHub authentication failed before posting").fontWeight(.semibold)
        Text("Check the Agent’s GitHub connection in settings.")
          .font(.caption)
          .foregroundStyle(.secondary)
      case .cancelled:
        Text("GitHub comment cancelled before posting").fontWeight(.semibold)
      case nil:
        if let login = comment.login { Text("GitHub · @\(login)").fontWeight(.semibold) }
      }
      if let target = comment.targetURL, let repository = comment.repository,
        let number = comment.number
      {
        switch comment.result {
        case .providerError, .verificationFailed:
          Link("Check the original thread in GitHub", destination: target)
        case .posted, nil:
          Link("\(repository)#\(number)", destination: target)
        case .authenticationRequired, .cancelled:
          EmptyView()
        }
      }
      if showBody { Text(comment.body).textSelection(.enabled) }
    }
  }
}
