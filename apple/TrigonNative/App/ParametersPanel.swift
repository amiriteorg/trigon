import SwiftUI

/// The Parameters table: user parameters and every feature's inputs, each an expression that
/// can use the others. Return in a field applies it (one undo step); user parameters are
/// added at the foot and deleted while nothing uses them.
struct ParametersPanel: View {
    let rows: [Parameter]
    var run: (String, [String: Any]) -> Void
    var close: () -> Void
    @State private var newName = ""
    @State private var newExpression = ""
    /// How tall the rows are, measured, so the list is no taller than they need.
    @State private var listHeight: CGFloat = 200

    var body: some View {
        PanelPane(icon: "tg_params", title: "Parameters", close: close) {
            // Adding sits at the top, above the on-screen keyboard.
            PanelSection("New Parameter") {
                HStack(spacing: Theme.Space.sm) {
                    field("Name", text: $newName).frame(width: 80)
                    field("Expression", text: $newExpression)
                    Button(action: addNew) {
                        Image(systemName: "plus").font(Theme.font(.body, weight: .semibold)).frame(width: 28, height: 26)
                            .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                    }
                    .buttonStyle(.plain)
                    .disabled(Parameter.add(name: newName, expression: newExpression) == nil)
                    .accessibilityLabel("Add parameter")
                }
                .onSubmit(addNew)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: Theme.Space.lg) {
                    PanelSection("User", divider: true) {
                        sectionList("User", rows.filter(\.isUser))
                    }
                    PanelSection("Model", divider: true) {
                        sectionList("Model", rows.filter { !$0.isUser })
                    }
                }
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { listHeight = $0 }
            }
            // As tall as its rows, up to a limit.
            .frame(height: min(420, listHeight))
        }
    }

    private func addNew() {
        guard let (c, p) = Parameter.add(name: newName, expression: newExpression) else { return }
        run(c, p)
        newName = ""; newExpression = ""
    }

    @ViewBuilder private func sectionList(_ title: String, _ list: [Parameter]) -> some View {
        if list.isEmpty {
            EmptyHint(
                icon: title == "User" ? "function" : "cube",
                title: title == "User" ? "No user parameters yet" : "No model parameters yet",
                detail: title == "User"
                    ? "Add a named parameter above, then use its name in any dimension or feature."
                    : "Model a feature in Design to inspect and drive its dimensions here."
            )
        }
        ForEach(list) { row in ParameterRow(row: row, run: run) }
    }

    private func field(_ prompt: String, text: Binding<String>) -> some View {
        TextField(prompt, text: text)
            .textFieldStyle(.plain).font(Theme.font(.body))
            .autocorrectionDisabled()
            #if os(iOS)
            .textInputAutocapitalization(.never)
            #endif
            .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.sm)
            .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
    }
}

/// One parameter: its name, its expression (edited in place) and what it comes to.
private struct ParameterRow: View {
    let row: Parameter
    var run: (String, [String: Any]) -> Void
    @State private var text = ""

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.Space.xxs) {
            HStack(spacing: Theme.Space.sm) {
                Text(row.label).font(Theme.font(.body)).lineLimit(1).frame(width: 110, alignment: .leading)
                TextField("Expression", text: $text)
                    .textFieldStyle(.plain).font(Theme.font(.body, monospacedDigits: true))
                    .autocorrectionDisabled()
                    #if os(iOS)
                    .textInputAutocapitalization(.never)
                    #endif
                    .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.xs)
                    .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                    .onSubmit { if let (c, p) = Parameter.change(row, to: text) { run(c, p) } }
                Text(row.valueText).font(Theme.font(.caption, monospacedDigits: true)).foregroundStyle(Theme.dim)
                    .lineLimit(1).frame(width: 64, alignment: .trailing)
                if row.isUser {
                    Button { run("parameters.delete", ["name": row.name]) } label: {
                        Image(systemName: "trash").font(Theme.font(.caption)).frame(width: 24, height: 24)
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(row.deletable ? Theme.text : Theme.dim)
                    .disabled(!row.deletable)
                    .accessibilityLabel("Delete \(row.name)")
                    .help(row.deletable ? "Delete" : "In use by \(row.usedBy.joined(separator: ", "))")
                }
            }
            if let e = row.error {
                Text(e).font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            } else if !row.comment.isEmpty {
                Text(row.comment).font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            }
        }
        .onAppear { text = row.expression }
        .onChange(of: row.expression) { text = row.expression }
    }
}
