import SwiftUI
import simd

/// The Static Stress panel: set the study up, solve, read the results.
struct StressPanel: View {
    @Binding var study: StressStudy
    let bodyName: String?
    /// Each solved case's result, by its name.
    let results: [String: StressResult]
    let solving: Bool
    /// Shows a solved case's field in the viewport.
    var showCase: (Int) -> Void
    @Binding var field: String?
    /// The last natural-frequency study, the mode shown, and showing another.
    var modal: ModalResult? = nil
    var shownMode = 0
    var showMode: (Int) -> Void = { _ in }
    /// The last heat study.
    var thermal: ThermalResult? = nil
    /// The last buckling study.
    var buckled: BucklingResult? = nil
    var solve: () -> Void
    var close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelHeader(icon: "tg_compute", title: title, close: close)
                .padding([.horizontal, .top], 14).padding(.bottom, 11)
            // The rest scrolls when a study's set-up and answer outgrow the screen.
            // The panel sits below the view cube, so 520 points keep it on a 13-inch iPad's screen.
            ScrollView { form.padding([.horizontal, .bottom], 14) }
                .frame(maxHeight: 520)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(width: Theme.panelWidth)
        .foregroundStyle(Theme.text)
        .glassPane()
    }

    /// The study's set-up, Solve, and its answer.
    private var form: some View {
        VStack(alignment: .leading, spacing: 11) {
            Picker("Study", selection: $study.kind) {
                Text("Stress").tag(StressStudy.Kind.stress)
                Text("Modes").tag(StressStudy.Kind.modes)
                Text("Heat").tag(StressStudy.Kind.heat)
                Text("Buckling").tag(StressStudy.Kind.buckling)
            }
            .labelsHidden().pickerStyle(.segmented)
            Text(bodyName.map { "On \($0)" } ?? hint)
                .font(.system(size: 11)).foregroundStyle(Theme.dim)
            row("Material") {
                ChoiceMenu(title: "Material", selection: $study.material, options: StressStudy.menu.map { ($0, StressStudy.title($0)) })
            }
            if study.material == StressStudy.custom {
                HStack(spacing: 6) {
                    numberField("E GPa", $study.customMaterial.stiffnessGPa)
                    numberField("ν", $study.customMaterial.poisson)
                }
                HStack(spacing: 6) {
                    numberField("Yield MPa", $study.customMaterial.yieldMPa)
                    numberField("kg/m³", $study.customMaterial.density)
                }
                if study.kind == .heat { numberField("W/m·K", $study.customMaterial.conductivity) }
            }
            if study.kind == .heat {
                pickField("Held", .held, count: study.heldFaces.count)
                row("At") { unitField("Temperature", $study.heldCelsius, "°C") }
                pickField("Heated", .heated, count: study.heatedFaces.count)
                row("Power") { unitField("Power", $study.watts, "W") }
                row("Air") {
                    Toggle("Cooled by the air", isOn: $study.airCooled).font(.system(size: 12)).tint(Theme.accent)
                }
                if study.airCooled {
                    HStack(spacing: 6) {
                        unitField("Film coefficient", $study.filmCoefficient, "W/m²K")
                        unitField("Air temperature", $study.airCelsius, "°C")
                    }
                    // Radiating too: 0 not at all, 1 a black body (painted or anodised about 0.85).
                    row("Radiates") { unitField("Emissivity", $study.emissivity, "ε") }
                }
                row("Over time") {
                    Toggle("", isOn: $study.overTime).labelsHidden().fixedSize().tint(Theme.accent).accessibilityLabel("Over time")
                    Spacer(minLength: 0)
                }
                if study.overTime {
                    HStack(spacing: 6) {
                        unitField("Duration", $study.overSeconds, "s")
                        unitField("Starting at", $study.startCelsius, "°C")
                    }
                }
            } else {
            pickField("Fixed", .fixed, count: study.fixed.count)
            }
            if study.kind == .heat {
            } else if study.kind == .modes {
                row("Modes") {
                    Stepper(value: $study.modeCount, in: 1...20) {
                        Text("\(study.modeCount)").font(.system(size: 12).monospacedDigit())
                    }
                }
            } else {
            row("Case") {
                HStack(spacing: 6) {
                    ChoiceMenu(title: "Case", selection: $study.current, options: study.cases.indices.map { ($0, study.cases[$0].name) })
                    Spacer(minLength: 0)
                    caseButton("plus", "Add load case") { study.addCase() }
                    caseButton("minus", "Remove load case") { study.removeCase() }.disabled(study.cases.count < 2)
                }
            }
            pickField("Loaded", .load, count: study.loaded.count)
            row("Load") {
                Picker("Load", selection: $study.loadKind) {
                    Text("Force").tag("force")
                    Text("Pressure").tag("pressure")
                }
                .labelsHidden().pickerStyle(.segmented)
            }
            if study.loadKind == "pressure" {
                row("Pressure") {
                    HStack(spacing: 4) {
                        TextField("Pressure", value: $study.pressure, format: .number)
                            .textFieldStyle(.plain).font(.system(size: 12).monospacedDigit())
                            #if os(iOS)
                            .keyboardType(.decimalPad)
                            #endif
                        Text("MPa").font(.system(size: 11)).foregroundStyle(Theme.dim)
                    }
                    .padding(.horizontal, 8).padding(.vertical, 5)
                    .background(Theme.field, in: RoundedRectangle(cornerRadius: 5))
                }
            } else {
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
            }
            row("Gravity") {
                Toggle("Own weight", isOn: $study.gravity)
                    .font(.system(size: 12)).tint(Theme.accent)
            }
            row("Warmed") {
                // The row names it; the switch alone (a hidden label still drew here).
                Toggle("", isOn: $study.warmed).labelsHidden().fixedSize().tint(Theme.accent).accessibilityLabel("Warmed")
                Spacer(minLength: 0)
            }
            if study.warmed {
                Picker("Warmed by", selection: $study.warmByHeat) {
                    Text("To a temperature").tag(false)
                    Text("By the Heat study").tag(true)
                }
                .labelsHidden().pickerStyle(.segmented)
                if !study.warmByHeat {
                    row("To") { unitField("Temperature", $study.warmCelsius, "°C") }
                }
                Text(study.warmByHeat ? "Its temperatures from the Heat study's set-up; stress-free at 20 °C." : "Warmed all through; stress-free at 20 °C.")
                    .font(.system(size: 11)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
            }
            if study.kind == .buckling {
                row("Shapes") {
                    Stepper(value: $study.modeCount, in: 1...20) {
                        Text("\(study.modeCount)").font(.system(size: 12).monospacedDigit())
                    }
                }
            }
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
            if study.kind == .modes {
                if let modal { modes(modal) }
            } else if study.kind == .heat {
                if let thermal { heat(thermal) }
            } else if study.kind == .buckling {
                if let buckled { buckling(buckled) }
            } else {
                if let r = results[study.shown.name] { self.results(r) }
                if results.count > 1 { caseTable }
            }
        }
    }

    private var title: String {
        switch study.kind {
        case .stress: "Static Stress"
        case .modes: "Natural Frequencies"
        case .heat: "Thermal"
        case .buckling: "Buckling"
        }
    }

    private var hint: String {
        switch study.kind {
        case .stress: "Tap the faces to hold fixed, then the faces to load."
        case .modes: "Tap the faces to hold fixed."
        case .heat: "Tap the faces held at a temperature, then the faces heated."
        case .buckling: "Tap the faces to hold fixed, then the faces to load: by how much the load could grow before the body buckles."
        }
    }

    /// A number with its unit after it, as the load's fields are.
    private func unitField(_ label: String, _ value: Binding<Double>, _ unit: String) -> some View {
        HStack(spacing: 4) {
            TextField(label, value: value, format: .number)
                .textFieldStyle(.plain).font(.system(size: 12).monospacedDigit())
                #if os(iOS)
                .keyboardType(.numbersAndPunctuation)
                #endif
            Text(unit).font(.system(size: 11)).foregroundStyle(Theme.dim)
        }
        .padding(.horizontal, 8).padding(.vertical, 5)
        .background(Theme.field, in: RoundedRectangle(cornerRadius: 5))
    }

    /// The buckling factors, lowest first; a tap shows that buckled shape on the body.
    @ViewBuilder private func buckling(_ r: BucklingResult) -> some View {
        Rectangle().fill(Theme.border).frame(height: 1)
        if let e = r.error {
            Text(e).font(.system(size: 11)).foregroundStyle(Theme.dim)
        } else {
            VStack(alignment: .leading, spacing: 4) {
                SectionCaption("BUCKLES AT THE LOAD")
                ForEach(r.factors.indices, id: \.self) { i in
                    Button { showMode(i) } label: {
                        HStack {
                            Text("Shape \(i + 1)").font(.system(size: 12, weight: i == shownMode ? .semibold : .regular))
                            Spacer()
                            Text(BucklingResult.factor(r.factors[i])).font(.system(size: 12, weight: i == shownMode ? .semibold : .regular).monospacedDigit())
                        }
                        .padding(.horizontal, 6).padding(.vertical, 3)
                        .background(i == shownMode ? Theme.field : .clear, in: RoundedRectangle(cornerRadius: 5))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(i == shownMode ? [.isSelected] : [])
                }
                if r.factors.count < study.modeCount {
                    Text("The other shapes lie too close together to part; ask for fewer, or a finer study.")
                        .font(.system(size: 11)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
                }
                Text(String(format: "%d elements, %.1f s. For a perfect body: real parts, with their flaws, buckle sooner.", r.elements, r.seconds))
                    .font(.system(size: 11)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    /// Over time: the hottest temperature against time, from the start to the end.
    private func historyChart(_ r: ThermalResult) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            GeometryReader { g in
                let points = ThermalResult.chart(r.history, from: study.startCelsius, size: g.size)
                Path { p in
                    p.move(to: CGPoint(x: 0, y: g.size.height))
                    points.forEach { p.addLine(to: $0) }
                }
                .stroke(Theme.text, style: StrokeStyle(lineWidth: 1.5, lineJoin: .round))
            }
            .frame(height: 70)
            .padding(6)
            .background(Theme.field, in: RoundedRectangle(cornerRadius: 6))
            .accessibilityLabel("The hottest temperature over time")
            HStack {
                Text("0 s").font(.system(size: 11))
                Spacer()
                Text(String(format: "%.0f s", r.history.last?.0 ?? 0)).font(.system(size: 11))
            }
            .foregroundStyle(Theme.dim)
        }
    }

    /// The heat study's answer: the coolest and hottest, and the colours between.
    @ViewBuilder private func heat(_ r: ThermalResult) -> some View {
        Rectangle().fill(Theme.border).frame(height: 1)
        if let e = r.error {
            Text(e).font(.system(size: 11)).foregroundStyle(Theme.dim)
        } else {
            VStack(alignment: .leading, spacing: 6) {
                number(r.history.isEmpty ? "Hottest" : "Hottest at the end", ThermalResult.celsius(r.hottest), strong: true)
                if !r.history.isEmpty { historyChart(r) }
                number("Coolest", ThermalResult.celsius(r.coolest))
                Text(String(format: "%d elements, %.1f s", r.elements, r.seconds)).font(.system(size: 11)).foregroundStyle(Theme.dim)
                VStack(spacing: 2) {
                    LinearGradient(colors: [Color(red: 0.10, green: 0.25, blue: 0.90), Color(red: 0.05, green: 0.75, blue: 0.95),
                                            Color(red: 0.20, green: 0.85, blue: 0.30), Color(red: 0.98, green: 0.85, blue: 0.15),
                                            Color(red: 0.90, green: 0.15, blue: 0.10)], startPoint: .leading, endPoint: .trailing)
                        .frame(height: 8).clipShape(Capsule())
                    HStack {
                        Text(ThermalResult.celsius(r.coolest)).font(.system(size: 11))
                        Spacer()
                        Text(ThermalResult.celsius(r.hottest)).font(.system(size: 11))
                    }
                    .foregroundStyle(Theme.dim)
                }
            }
        }
    }

    private func numberField(_ label: String, _ value: Binding<Double>) -> some View {
        HStack(spacing: 4) {
            Text(label).font(.system(size: 11)).foregroundStyle(Theme.dim).fixedSize()
            TextField(label, value: value, format: .number)
                .textFieldStyle(.plain).font(.system(size: 12).monospacedDigit())
                #if os(iOS)
                .keyboardType(.decimalPad)
                #endif
        }
        .padding(.horizontal, 7).padding(.vertical, 5)
        .background(Theme.field, in: RoundedRectangle(cornerRadius: 5))
    }

    private var canSolve: Bool {
        let bodies = [study.body ?? -1: "body"]
        let json = switch study.kind {
        case .modes: study.modesJSON(bodies: bodies)
        case .heat: study.heatJSON(bodies: bodies)
        case .buckling: study.bucklingJSON(bodies: bodies)
        case .stress: study.json(bodies: bodies)
        }
        return !solving && json != nil
    }

    /// The modes found, lowest first; a tap shows that mode's movement on the body.
    @ViewBuilder private func modes(_ r: ModalResult) -> some View {
        Rectangle().fill(Theme.border).frame(height: 1)
        if let e = r.error {
            Text(e).font(.system(size: 11)).foregroundStyle(Theme.dim)
        } else {
            VStack(alignment: .leading, spacing: 4) {
                SectionCaption("MODES")
                ForEach(r.frequencies.indices, id: \.self) { i in
                    Button { showMode(i) } label: {
                        HStack {
                            Text("Mode \(i + 1)").font(.system(size: 12, weight: i == shownMode ? .semibold : .regular))
                            Spacer()
                            Text(ModalResult.hertz(r.frequencies[i])).font(.system(size: 12, weight: i == shownMode ? .semibold : .regular).monospacedDigit())
                        }
                        .padding(.horizontal, 6).padding(.vertical, 3)
                        .background(i == shownMode ? Theme.field : .clear, in: RoundedRectangle(cornerRadius: 5))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(i == shownMode ? [.isSelected] : [])
                }
                Text(String(format: "%d elements, %.1f s. Colour: how far each place moves in the mode shown.", r.elements, r.seconds))
                    .font(.system(size: 11)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func caseButton(_ icon: String, _ label: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon).font(.system(size: 11, weight: .semibold)).frame(width: 26, height: 24)
                .background(Theme.field, in: RoundedRectangle(cornerRadius: 5))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }

    /// Every solved case side by side, the worst marked; a tap shows that case.
    private var caseTable: some View {
        let worst = StressResult.worst(results)
        return VStack(alignment: .leading, spacing: 4) {
            SectionCaption("CASES")
            ForEach(study.cases.indices, id: \.self) { i in
                let c = study.cases[i]
                if let r = results[c.name] {
                    Button { showCase(i) } label: {
                        HStack(spacing: 6) {
                            Text(c.name).font(.system(size: 12, weight: i == study.current ? .semibold : .regular))
                            if c.name == worst { Text("worst").font(.system(size: 11, weight: .semibold)).foregroundStyle(Theme.dim) }
                            Spacer()
                            Text(r.error == nil ? StressResult.figures(r.maxStress, "MPa") : "failed").font(.system(size: 11).monospacedDigit())
                            if let f = r.safetyFactor { Text("SF " + StressResult.figures(f)).font(.system(size: 11).monospacedDigit()).foregroundStyle(Theme.dim) }
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .disabled(solving)
                }
            }
        }
    }

    @ViewBuilder private func results(_ r: StressResult) -> some View {
        Rectangle().fill(Theme.border).frame(height: 1)
        if let e = r.error {
            Text(e).font(.system(size: 11)).foregroundStyle(Theme.dim)
        } else {
            VStack(alignment: .leading, spacing: 6) {
                number("Largest stress", StressResult.figures(r.maxStress, "MPa"))
                number("Largest displacement", StressResult.figures(r.maxDisplacement, "mm"))
                if let s = r.safetyFactor { number("Safety factor", StressResult.figures(s), strong: true) }
                Text(String(format: "%d elements, %.1f s", r.elements, r.seconds)).font(.system(size: 11)).foregroundStyle(Theme.dim)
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
                        Text("0").font(.system(size: 11))
                        Spacer()
                        Text(field == "displacement" ? StressResult.figures(r.maxDisplacement, "mm") : StressResult.figures(r.maxStress, "MPa"))
                            .font(.system(size: 11))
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

/// The Wind Tunnel panel: the bodies, the fluid, its speed and direction, Quick or Fine; the
/// forces, the surface pressure (blue low, red high) and the air's speed on a slice once run.
struct WindPanel: View {
    @Binding var wind: WindStudy
    let bodyName: String?
    let result: WindResult?
    let running: Bool
    var run: () -> Void
    var close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 11) {
            PanelHeader(icon: "tg_spin", title: "Wind Tunnel", close: close)
            Text(bodyName.map { "In the tunnel: \($0)" } ?? "Tap the bodies to put in the tunnel.")
                .font(.system(size: 11)).foregroundStyle(Theme.dim)
            row("Fluid") {
                Picker("Fluid", selection: $wind.fluid) { Text("Air").tag("air"); Text("Water").tag("water") }
                    .labelsHidden().pickerStyle(.segmented)
            }
            row("Speed") {
                HStack(spacing: 4) {
                    TextField("Speed", value: $wind.speed, format: .number)
                        .textFieldStyle(.plain).font(.system(size: 12).monospacedDigit())
                        #if os(iOS)
                        .keyboardType(.decimalPad)
                        #endif
                    Text("m/s").font(.system(size: 11)).foregroundStyle(Theme.dim)
                }
                .padding(.horizontal, 8).padding(.vertical, 5)
                .background(Theme.field, in: RoundedRectangle(cornerRadius: 5))
            }
            row("Flow") {
                Picker("Flow", selection: $wind.direction) { ForEach(StressStudy.directions, id: \.self) { Text($0).tag($0) } }
                    .labelsHidden().pickerStyle(.segmented)
            }
            row("Lattice") {
                Picker("Lattice", selection: $wind.fine) { Text("Quick").tag(false); Text("Fine").tag(true) }
                    .labelsHidden().pickerStyle(.segmented)
            }
            Button(action: run) {
                HStack(spacing: 6) {
                    if running { ProgressView().controlSize(.small) }
                    Text(running ? "Running…" : "Run").font(.system(size: 13, weight: .semibold))
                }
                .frame(maxWidth: .infinity).padding(.vertical, 8)
                .foregroundStyle(canRun ? Theme.graphite : Theme.dim)
                .background(canRun ? Theme.accent : Theme.field, in: RoundedRectangle(cornerRadius: 8))
            }
            .buttonStyle(.plain)
            .disabled(!canRun)
            if let r = result {
                Rectangle().fill(Theme.border).frame(height: 1)
                if let e = r.error {
                    Text(e).font(.system(size: 11)).foregroundStyle(Theme.dim)
                } else {
                    number("Drag", StressResult.figures(r.drag, "N"))
                    number("Drag coefficient", StressResult.figures(r.dragCoefficient), strong: true)
                    number("Lift", StressResult.figures(r.lift, "N"))
                    number("Reynolds number", StressResult.figures(r.reynolds))
                    Text(String(format: "%@, %.1f s · pressure: blue low, red high", r.converged ? "Converged" : "Not converged", r.seconds))
                        .font(.system(size: 11)).foregroundStyle(Theme.dim)
                    if let slice = r.slice, let image = slice.image {
                        Image(decorative: image, scale: 1)
                            .resizable().interpolation(.high)
                            .aspectRatio(slice.width / slice.height, contentMode: .fit)
                            .clipShape(RoundedRectangle(cornerRadius: 5))
                            .accessibilityLabel("Air speed on a slice along the flow")
                        Text("Air speed along the flow, through the middle: blue still, red \(StressResult.figures(slice.top, "m/s"))")
                            .font(.system(size: 11)).foregroundStyle(Theme.dim)
                    }
                }
            }
        }
        .padding(14)
        .frame(width: Theme.panelWidth)
        .foregroundStyle(Theme.text)
        .glassPane()
    }

    private var canRun: Bool { !running && !wind.bodies.isEmpty && wind.speed > 0 }

    private func number(_ label: String, _ value: String, strong: Bool = false) -> some View {
        HStack {
            Text(label).font(.system(size: 12)).foregroundStyle(Theme.dim)
            Spacer()
            Text(value).font(.system(size: 13, weight: strong ? .semibold : .regular).monospacedDigit())
        }
    }

    private func row<C: View>(_ label: String, @ViewBuilder _ content: () -> C) -> some View {
        HStack(spacing: 10) {
            Text(label).font(.system(size: 12)).foregroundStyle(Theme.dim).frame(width: 70, alignment: .leading)
            content().frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

extension FlowSlice {
    /// The slice as a picture for the panel.
    var image: CGImage? {
        let data = Data(pixels()) as CFData
        guard let provider = CGDataProvider(data: data) else { return nil }
        return CGImage(width: columns, height: rows, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: columns * 4,
                       space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                       provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }
}
