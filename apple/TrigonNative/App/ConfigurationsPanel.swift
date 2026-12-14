import SwiftUI

/// Configurations: the design's variants. A tap makes one the design's; New copies the active
/// one; the active one's values are edited in place; Add Column configures a parameter or a
/// feature's suppression.
struct ConfigurationsPanel: View {
    let table: ConfigTable
    /// The user parameters and the history's features, offered as new columns.
    let parameters: [String]
    let features: [String]
    var run: (String, [String: Any]) -> Void
    var close: () -> Void
    @State private var renaming: ConfigTable.Row?
    @State private var newName = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            PanelHeader(icon: "tg_config", title: "Configurations", close: close)
            if table.isEmpty {
                Text("Make variants of this design: add a parameter or a feature to configure, then a configuration for each variant.")
                    .font(.system(size: 11)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
            } else {
                rows
            }
            HStack(spacing: 8) {
                addColumn
                if !table.isEmpty {
                    Button { let (c, p) = table.addRow(from: table.activeRow); run(c, p) } label: {
                        Label("New", systemImage: "plus").font(.system(size: 12, weight: .medium))
                            .padding(.horizontal, 10).frame(height: 28).background(Theme.field, in: RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("New configuration")
                }
            }
            if let active = table.activeRow, !table.columns.isEmpty {
                Rectangle().fill(Theme.border).frame(height: 1)
                Text(active.name.uppercased()).font(.system(size: 10, weight: .medium)).tracking(0.6).foregroundStyle(Theme.dim)
                ForEach(table.columns) { column in CellRow(row: active, column: column, run: run) }
            }
        }
        .padding(14)
        .frame(width: 340)
        .foregroundStyle(Theme.text)
        .glassPane()
        .alert("Rename Configuration", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
            TextField("Name", text: $newName)
            Button("Rename") { if let r = renaming, let (c, p) = ConfigTable.rename(r, to: newName) { run(c, p) }; renaming = nil }
            Button("Cancel", role: .cancel) { renaming = nil }
        }
    }

    /// Each configuration: a tap makes it the design's.
    private var rows: some View {
        VStack(spacing: 4) {
            ForEach(table.rows) { row in
                let active = row.name == table.active
                Button { if !active { let (c, p) = ConfigTable.activate(row); run(c, p) } } label: {
                    HStack(spacing: 8) {
                        Image(systemName: active ? "checkmark.circle.fill" : "circle").font(.system(size: 14))
                            .foregroundStyle(active ? Theme.text : Theme.dim)
                        Text(row.name).font(.system(size: 13, weight: active ? .semibold : .regular)).lineLimit(1)
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 10).frame(height: 34)
                    .background(active ? Color.white.opacity(0.12) : Theme.field, in: RoundedRectangle(cornerRadius: 7))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(active ? [.isSelected] : [])
                .contextMenu {
                    Button("Rename", systemImage: "pencil") { newName = row.name; renaming = row }
                    Button("Update from Design", systemImage: "arrow.down.doc") { let (c, p) = ConfigTable.update(row); run(c, p) }
                    if table.rows.count > 1 {
                        Divider()
                        Button("Delete", systemImage: "trash", role: .destructive) { let (c, p) = ConfigTable.delete(row); run(c, p) }
                    }
                }
            }
        }
    }

    /// Configures a parameter or a feature's suppression that is not configured yet.
    private var addColumn: some View {
        let configured = Set(table.columns.map(\.key))
        let freeParameters = parameters.filter { !configured.contains("param:\($0)") }
        let freeFeatures = features.filter { !configured.contains("suppress:\($0)") }
        return Menu {
            if !freeParameters.isEmpty {
                Section("Parameter") {
                    ForEach(freeParameters, id: \.self) { name in
                        Button(name) { if let (c, p) = ConfigTable.configure(parameters: [name]) { run(c, p) } }
                    }
                }
            }
            if !freeFeatures.isEmpty {
                Section("Feature (on or off)") {
                    ForEach(freeFeatures, id: \.self) { name in
                        Button(name) { if let (c, p) = ConfigTable.configure(features: [name]) { run(c, p) } }
                    }
                }
            }
            if freeParameters.isEmpty && freeFeatures.isEmpty {
                Text("Add a parameter first (Utilities > Parameters)")
            }
        } label: {
            Label("Add Column", systemImage: "tablecells.badge.ellipsis").font(.system(size: 12, weight: .medium))
                .padding(.horizontal, 10).frame(height: 28).background(Theme.field, in: RoundedRectangle(cornerRadius: 6))
        }
        .menuStyle(.button).buttonStyle(.plain)
    }
}

/// One configured value of the active configuration: a parameter's expression, edited in place,
/// or whether a feature is in it.
private struct CellRow: View {
    let row: ConfigTable.Row
    let column: ConfigTable.Column
    var run: (String, [String: Any]) -> Void
    @State private var text = ""

    var body: some View {
        HStack(spacing: 6) {
            Text(column.label).font(.system(size: 12)).lineLimit(1).frame(width: 110, alignment: .leading)
            switch column.kind {
            case .parameter:
                TextField("Expression", text: $text)
                    .textFieldStyle(.plain).font(.system(size: 12).monospacedDigit())
                    .autocorrectionDisabled()
                    #if os(iOS)
                    .textInputAutocapitalization(.never)
                    #endif
                    .padding(.horizontal, 7).padding(.vertical, 4)
                    .background(Theme.field, in: RoundedRectangle(cornerRadius: 5))
                    .onSubmit { apply(text) }
            case .suppression:
                Toggle("Included", isOn: Binding(get: { !row.suppresses(column.key) }, set: { apply($0 ? "false" : "true") }))
                    .labelsHidden().toggleStyle(.switch).tint(Theme.accent)
                Text(row.suppresses(column.key) ? "Suppressed" : "Included").font(.system(size: 11)).foregroundStyle(Theme.dim)
                Spacer(minLength: 0)
            case .other:
                Text(row.values[column.key] ?? "").font(.system(size: 11)).foregroundStyle(Theme.dim)
                Spacer(minLength: 0)
            }
            if let (c, p) = ConfigTable.removeColumn(column) {
                Button { run(c, p) } label: { Image(systemName: "minus.circle").font(.system(size: 12)).frame(width: 24, height: 24) }
                    .buttonStyle(.plain).foregroundStyle(Theme.dim)
                    .accessibilityLabel("Stop configuring \(column.label)")
            }
        }
        .onAppear { text = row.values[column.key] ?? "" }
        .onChange(of: row.values[column.key]) { text = row.values[column.key] ?? "" }
    }

    /// Sets the cell; the design takes it at once (the active configuration is the design's).
    private func apply(_ value: String) {
        guard let (c, p) = ConfigTable.set(row, column, to: value) else { return }
        run(c, p)
    }
}
