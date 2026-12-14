import Foundation

/// What the app says when something went wrong, worded for people: the engine's messages name
/// its commands and parameters ("invalid parameters for `canvas.decal`: no face of a body is at
/// …"), which say nothing to someone tapping a model.
enum EngineMessage {
    /// How long a message stays before it goes on its own, seconds.
    static let shownFor: Double = 8

    /// `raw` as the banner shows it: the command-and-parameter preamble dropped, code quotes
    /// taken off, long coordinates rounded, the first letter capitalised, one full stop.
    static func friendly(_ raw: String) -> String {
        var s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        // "invalid parameters for `x`: …", "`x`: …", "x failed: …"
        for prefix in [#"^invalid parameters? for `[^`]+`:\s*"#, #"^`[a-z0-9_.]+`:\s*"#, #"^[a-z0-9_]+\.[a-z0-9_.]+(:| failed:)\s*"#] {
            if let r = s.range(of: prefix, options: [.regularExpression, .caseInsensitive]) { s.removeSubrange(r) }
        }
        s = s.replacingOccurrences(of: "`", with: "")
        // 16.847735377397 → 16.85
        if let re = try? NSRegularExpression(pattern: #"-?\d+\.\d{3,}"#) {
            let ns = s as NSString
            var out = ""
            var last = 0
            for m in re.matches(in: s, range: NSRange(location: 0, length: ns.length)) {
                out += ns.substring(with: NSRange(location: last, length: m.range.location - last))
                let v = Double(ns.substring(with: m.range)) ?? 0
                out += String(format: "%g", (v * 100).rounded() / 100)
                last = m.range.location + m.range.length
            }
            out += ns.substring(from: last)
            s = out
        }
        guard let first = s.first else { return "Something went wrong." }
        s = first.uppercased() + s.dropFirst()
        if !(s.hasSuffix(".") || s.hasSuffix("?") || s.hasSuffix("!")) { s += "." }
        return s
    }
}
