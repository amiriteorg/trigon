import Foundation

/// The design's configurations (`config.table`): named rows that each set the configured
/// parameters and feature suppressions, one of them active. Fusion's and Inventor's design
/// variants (sizes of a part, a part with or without a feature).
struct ConfigTable: Equatable {
    /// A configured value: a parameter, a feature's suppression, or something the app shows
    /// but does not edit here (a joint, a material…).
    struct Column: Identifiable, Equatable {
        enum Kind: Equatable { case parameter(String), suppression(String), other }
        let key: String
        let kind: Kind
        var id: String { key }

        var label: String {
            switch kind {
            case .parameter(let name): name
            case .suppression(let feature): feature
            case .other: key
            }
        }
    }

    struct Row: Identifiable, Equatable {
        let id: Int
        let name: String
        let values: [String: String]

        /// Whether the row suppresses `feature`'s column `key`.
        func suppresses(_ key: String) -> Bool { values[key] == "true" }
    }

    var columns: [Column] = []
    var rows: [Row] = []
    var active: String?

    var isEmpty: Bool { rows.isEmpty }
    var activeRow: Row? { rows.first { $0.name == active } }

    init() {}

    /// `config.table`'s answer.
    init(_ json: [String: Any]) {
        columns = (json["columns"] as? [String] ?? []).map { key in
            if key.hasPrefix("param:") { return Column(key: key, kind: .parameter(String(key.dropFirst(6)))) }
            if key.hasPrefix("suppress:") { return Column(key: key, kind: .suppression(String(key.dropFirst(9)))) }
            return Column(key: key, kind: .other)
        }
        rows = (json["rows"] as? [[String: Any]] ?? []).compactMap { r in
            guard let id = (r["id"] as? NSNumber)?.intValue, let name = r["name"] as? String else { return nil }
            let values = (r["values"] as? [String: Any] ?? [:]).compactMapValues { v -> String? in
                if let s = v as? String { return s }
                if let b = v as? Bool { return b ? "true" : "false" }
                return (v as? NSNumber)?.stringValue
            }
            return Row(id: id, name: name, values: values)
        }
        active = json["active"] as? String
    }

    // MARK: Commands

    /// Makes a row the design's configuration.
    static func activate(_ row: Row) -> (String, [String: Any]) { ("config.activate", ["row": row.name]) }

    /// Configures more of the design: parameters and features (by name) become columns.
    static func configure(parameters: [String] = [], features: [String] = []) -> (String, [String: Any])? {
        guard !parameters.isEmpty || !features.isEmpty else { return nil }
        var p: [String: Any] = [:]
        if !parameters.isEmpty { p["params"] = parameters }
        if !features.isEmpty { p["features"] = features }
        return ("config.configure", p)
    }

    /// Stops configuring a column.
    static func removeColumn(_ column: Column) -> (String, [String: Any])? {
        switch column.kind {
        case .parameter(let name): ("config.column", ["param": name, "delete": true])
        case .suppression(let feature): ("config.column", ["feature": feature, "delete": true])
        case .other: nil
        }
    }

    /// A new row named after the others ("Config 2", …), a copy of `from`.
    func addRow(from: Row?) -> (String, [String: Any]) {
        let names = Set(rows.map(\.name))
        let name = (rows.count + 1...rows.count + 100).map { "Config \($0)" }.first { !names.contains($0) } ?? "Config \(rows.count + 1)"
        var p: [String: Any] = ["name": name]
        if let from { p["from"] = from.name }
        return ("config.row", p)
    }

    /// Sets one cell of `row` (the design takes it at once when the row is active, one undo
    /// step); nil when the text is empty or unchanged.
    static func set(_ row: Row, _ column: Column, to value: String) -> (String, [String: Any])? {
        let v = value.trimmingCharacters(in: .whitespaces)
        guard !v.isEmpty, v != row.values[column.key], column.kind != .other else { return nil }
        return ("trigon.config_set", ["row": row.name, "values": [column.key: v]])
    }

    static func rename(_ row: Row, to name: String) -> (String, [String: Any])? {
        let n = name.trimmingCharacters(in: .whitespaces)
        guard !n.isEmpty, n != row.name else { return nil }
        return ("config.row", ["name": row.name, "rename": n])
    }

    static func delete(_ row: Row) -> (String, [String: Any]) { ("config.row", ["name": row.name, "delete": true]) }

    /// Takes the design as it is now into `row` (and makes it active).
    static func update(_ row: Row) -> (String, [String: Any]) { ("config.update_from_design", ["row": row.name]) }
}
