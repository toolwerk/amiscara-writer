/// The two ways of an anchor between the core and the list of findings, in a file of its
/// own so `scripts/almanac-store-test.sh` tests them without the app.

extension FindingAnchor {
    init(_ anchor: LineAnchor) {
        self.init(line: anchor.line, place: anchor.place, alone: anchor.alone, file: anchor.file)
    }

    /// The anchor as the core takes it.
    var core: LineAnchor {
        LineAnchor(line: line, place: place, alone: alone, file: file)
    }
}
