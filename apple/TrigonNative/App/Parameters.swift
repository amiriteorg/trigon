import Foundation

/// A row of the Parameters table (`parameters.list`): a user parameter, or a feature's or
/// sketch dimension's input, with its expression and what it comes to.
struct Parameter: Identifiable, Equatable {
    let name: String
    let expression: String
    let unit: String
    let value: Double
    /// `user`, `feature` or `sketch`.
    let source: String
    var feature = ""
    var input = ""
    var comment = ""
    var usedBy: [String] = []
    var error: String?

    var id: String { name }
    var isUser: Bool { source == "user" }

    /// What the row is called: a user parameter by its name, an input by its feature and input.
    var label: String { isUser || feature.isEmpty ? name : "\(feature) · \(input.isEmpty ? name : input)" }

    /// The value in its unit, to six significant figures.
    var valueText: String {
        let number = String(format: "%.6g", value)
        return unit.isEmpty ? number : "\(number) \(unit)"
    }

    /// A user parameter nothing uses can go; a feature's input stays with its feature.
    var deletable: Bool { isUser && usedBy.isEmpty }

    /// The rows of `parameters.list`'s answer: user parameters first, then the model's.
    static func rows(_ json: [String: Any]) -> [Parameter] {
        let rows = (json["parameters"] as? [[String: Any]] ?? []).compactMap { r -> Parameter? in
            guard let name = r["name"] as? String, let expression = r["expression"] as? String else { return nil }
            return Parameter(name: name, expression: expression, unit: r["unit"] as? String ?? "",
                             value: (r["value"] as? NSNumber)?.doubleValue ?? 0, source: r["source"] as? String ?? "",
                             feature: r["feature"] as? String ?? "", input: r["input"] as? String ?? "",
                             comment: r["comment"] as? String ?? "", usedBy: r["used_by"] as? [String] ?? [],
                             error: r["error"] as? String)
        }
        return rows.filter(\.isUser) + rows.filter { !$0.isUser }
    }

    /// The command that sets `row` to `text`, or nil when that changes nothing.
    static func change(_ row: Parameter, to text: String) -> (String, [String: Any])? {
        let e = text.trimmingCharacters(in: .whitespaces)
        guard !e.isEmpty, e != row.expression else { return nil }
        return ("parameters.change", ["name": row.name, "expression": e])
    }

    /// The command that adds a user parameter, or nil while it has no name or expression.
    static func add(name: String, expression: String) -> (String, [String: Any])? {
        let n = name.trimmingCharacters(in: .whitespaces), e = expression.trimmingCharacters(in: .whitespaces)
        guard !n.isEmpty, !e.isEmpty else { return nil }
        return ("parameters.change", ["name": n, "expression": e])
    }
}
