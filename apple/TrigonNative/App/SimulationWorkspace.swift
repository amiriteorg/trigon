import SwiftUI
import simd

/// A static stress study being set up: the body (from the first face picked), the faces held
/// fixed and the faces loaded, the force and its direction, the material.
struct StressStudy: Equatable {
    enum Field: String { case fixed, load }

    var material = "steel"
    var fixed: [Pick] = []
    var loaded: [Pick] = []
    /// Which list a tap on a face goes into.
    var picking: Field = .fixed
    var force = 1000.0
    var direction = "-Z"
    var elements = 20000

    static let materials = ["steel", "stainless", "aluminium", "titanium", "abs", "pla", "nylon"]
    static let directions = ["+X", "-X", "+Y", "-Y", "+Z", "-Z"]

    /// The body the study is on: the first face picked's.
    var body: Int? { (fixed + loaded).first?.body }

    /// Whether a tap goes into the study: a face, of the study's body once there is one.
    func takes(_ pick: Pick) -> Bool { pick.kind == .face && (body == nil || body == pick.body) }

    /// A tap adds the face to the list being picked, or takes it out when it is in already.
    mutating func toggle(_ pick: Pick) {
        guard takes(pick) else { return }
        let same = { (p: Pick) in p.body == pick.body && p.index == pick.index }
        switch picking {
        case .fixed:
            if let i = fixed.firstIndex(where: same) { fixed.remove(at: i) } else { fixed.append(pick); loaded.removeAll(where: same) }
        case .load:
            if let i = loaded.firstIndex(where: same) { loaded.remove(at: i) } else { loaded.append(pick); fixed.removeAll(where: same) }
        }
    }

    var vector: [Double] {
        let sign: Double = direction.hasPrefix("-") ? -1 : 1
        switch direction.last {
        case "X": return [sign * force, 0, 0]
        case "Y": return [0, sign * force, 0]
        default: return [0, 0, sign * force]
        }
    }

    /// The study as `tc_simulate` takes it, or nil while something is missing.
    func json(bodies: [Int: String]) -> [String: Any]? {
        guard let b = body, let name = bodies[b], !fixed.isEmpty, !loaded.isEmpty, force > 0 else { return nil }
        return ["body": name, "material": material, "fixed": fixed.map(\.index),
                "loads": [["faces": loaded.map(\.index), "force": vector]], "elements": elements]
    }
}

/// A finished study's numbers.
struct StressResult: Equatable {
    var maxStress = 0.0
    var maxDisplacement = 0.0
    var safetyFactor: Double?
    var yield: Double?
    var elements = 0
    var seconds = 0.0
    var error: String?

    init(error: String) { self.error = error }

    init(json: [String: Any], seconds: Double) {
        func d(_ k: String) -> Double? { (json[k] as? NSNumber)?.doubleValue }
        maxStress = d("max_von_mises") ?? 0
        maxDisplacement = d("max_displacement") ?? 0
        safetyFactor = d("safety_factor")
        yield = d("yield_strength")
        elements = (json["elements"] as? NSNumber)?.intValue ?? 0
        self.seconds = seconds
    }
}

/// The Static Stress panel: set the study up, solve, read the results.
struct StressPanel: View {
    @Binding var study: StressStudy
    let bodyName: String?
    let result: StressResult?
    let solving: Bool
    @Binding var field: String?
    var solve: () -> Void
    var close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 11) {
            PanelHeader(icon: "sc_compute", title: "Static Stress", close: close)
            Text(bodyName.map { "On \($0)" } ?? "Tap the faces to hold fixed, then the faces to load.")
                .font(.system(size: 11)).foregroundStyle(Theme.dim)
            row("Material") {
                Picker("Material", selection: $study.material) {
                    ForEach(StressStudy.materials, id: \.self) { Text($0 == "abs" || $0 == "pla" ? $0.uppercased() : $0.capitalized).tag($0) }
                }
                .labelsHidden().pickerStyle(.menu).tint(Theme.text)
            }
            pickField("Fixed", .fixed, count: study.fixed.count)
            pickField("Load", .load, count: study.loaded.count)
            row("Force") {
                HStack(spacing: 4) {
                    TextField("Force", value: $study.force, format: .number)
                        .textFieldStyle(.plain).font(.system(size: 12).monospacedDigit())
                        #if os(iOS)
                        .keyboardType(.decimalPad)
                        #endif
                    Text("N").font(.system(size: 11)).foregroundStyle(Theme.dim)
                }
                .padding(.horizontal, 8).padding(.vertical, 5)
                .background(Theme.field, in: RoundedRectangle(cornerRadius: 5))
            }
            row("Direction") {
                Picker("Direction", selection: $study.direction) {
                    ForEach(StressStudy.directions, id: \.self) { Text($0).tag($0) }
                }
                .labelsHidden().pickerStyle(.segmented)
            }
            Button(action: solve) {
                HStack(spacing: 6) {
                    if solving { ProgressView().controlSize(.small) }
                    Text(solving ? "Solving…" : "Solve").font(.system(size: 13, weight: .semibold))
                }
                .frame(maxWidth: .infinity).padding(.vertical, 8)
                .foregroundStyle(canSolve ? Theme.graphite : Theme.dim)
                .background(canSolve ? Theme.accent : Theme.field, in: RoundedRectangle(cornerRadius: 8))
            }
            .buttonStyle(.plain)
            .disabled(!canSolve)
            if let r = result { results(r) }
        }
        .padding(14)
        .frame(width: 300)
        .foregroundStyle(Theme.text)
        .glassPane()
    }

    private var canSolve: Bool { !solving && study.body != nil && !study.fixed.isEmpty && !study.loaded.isEmpty && study.force > 0 }

    @ViewBuilder private func results(_ r: StressResult) -> some View {
        Rectangle().fill(Theme.border).frame(height: 1)
        if let e = r.error {
            Text(e).font(.system(size: 11)).foregroundStyle(Theme.dim)
        } else {
            VStack(alignment: .leading, spacing: 6) {
                number("Largest stress", String(format: "%.1f MPa", r.maxStress))
                number("Largest displacement", String(format: "%.4f mm", r.maxDisplacement))
                if let s = r.safetyFactor { number("Safety factor", String(format: "%.2f", s), strong: true) }
                Text(String(format: "%d elements, %.1f s", r.elements, r.seconds)).font(.system(size: 10)).foregroundStyle(Theme.dim)
            }
            Picker("Show", selection: $field) {
                Text("Stress").tag(String?.some("stress"))
                Text("Displacement").tag(String?.some("displacement"))
                Text("Off").tag(String?.none)
            }
            .labelsHidden().pickerStyle(.segmented)
            if field != nil {
                // The colour map's legend: none to the largest.
                VStack(spacing: 2) {
                    LinearGradient(colors: [Color(red: 0.10, green: 0.25, blue: 0.90), Color(red: 0.05, green: 0.75, blue: 0.95),
                                            Color(red: 0.20, green: 0.85, blue: 0.30), Color(red: 0.98, green: 0.85, blue: 0.15),
                                            Color(red: 0.90, green: 0.15, blue: 0.10)], startPoint: .leading, endPoint: .trailing)
                        .frame(height: 8).clipShape(Capsule())
                    HStack {
                        Text("0").font(.system(size: 10))
                        Spacer()
                        Text(field == "displacement" ? String(format: "%.4f mm", r.maxDisplacement) : String(format: "%.1f MPa", r.maxStress))
                            .font(.system(size: 10))
                    }
                    .foregroundStyle(Theme.dim)
                }
            }
        }
    }

    private func number(_ label: String, _ value: String, strong: Bool = false) -> some View {
        HStack {
            Text(label).font(.system(size: 12)).foregroundStyle(Theme.dim)
            Spacer()
            Text(value).font(.system(size: 13, weight: strong ? .semibold : .regular).monospacedDigit())
        }
    }

    private func pickField(_ label: String, _ which: StressStudy.Field, count: Int) -> some View {
        row(label) {
            Button { study.picking = which } label: {
                Text(count == 0 ? "Select faces" : "\(count) face\(count == 1 ? "" : "s")")
                    .font(.system(size: 12))
                    .foregroundStyle(count == 0 ? Theme.dim : Theme.text)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 8).padding(.vertical, 5)
                    .background(Theme.accent.opacity(study.picking == which ? 0.22 : 0), in: RoundedRectangle(cornerRadius: 5))
                    .overlay(RoundedRectangle(cornerRadius: 5).stroke(study.picking == which ? Theme.accent : Theme.border))
            }
            .buttonStyle(.plain)
        }
    }

    private func row<C: View>(_ label: String, @ViewBuilder _ content: () -> C) -> some View {
        HStack(spacing: 10) {
            Text(label).font(.system(size: 12)).foregroundStyle(Theme.dim).frame(width: 70, alignment: .leading)
            content().frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}
