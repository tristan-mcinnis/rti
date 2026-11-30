import XCTest
import RTICore

/// Locks the filename→sort-stamp parsing that orders meetings newest-first —
/// the core of recency-aware retrieval. A session note with a time must sort
/// above a date-only meeting note on the same day.
final class VaultMeetingsTests: XCTestCase {
    func testDateAndTime() {
        XCTAssertEqual(VaultMeetings.parseStamp("rti-session-20260622-1630.md"), "202606221630")
    }

    func testDateOnlyPadsToMidnight() {
        XCTAssertEqual(VaultMeetings.parseStamp("20260615-briefing-running-concept.md"), "202606150000")
    }

    func testNoDateIsNil() {
        XCTAssertNil(VaultMeetings.parseStamp("PROJECT.md"))
    }

    func testTimedSessionSortsAboveDateOnlySameDay() {
        let timed = VaultMeetings.parseStamp("rti-session-20260622-1630.md")!
        let dateOnly = VaultMeetings.parseStamp("20260622-some-meeting.md")!
        XCTAssertGreaterThan(timed, dateOnly)
    }

    func testNewerDateSortsAbove() {
        let newer = VaultMeetings.parseStamp("rti-session-20260622-0900.md")!
        let older = VaultMeetings.parseStamp("rti-session-20260615-1900.md")!
        XCTAssertGreaterThan(newer, older)
    }

    // MARK: - Where /meeting files notes (2026-11-30)

    /// The `/meeting` skill files a routed note in
    /// `<root>/<client>/<year>/<project>/07-fieldwork/transcripts/meeting/`,
    /// and leaves an unrouted one in the meetings inbox. Before 2026-11-30 RTI
    /// read only the inbox and an old vault folder, so routed notes were
    /// invisible to "what was the last meeting".
    private func makeTree() throws -> (top: URL, kb: URL, roots: [ProjectRoots.Root], now: Date) {
        let fm = FileManager.default
        let top = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let root = top.appendingPathComponent("Work")
        let project = root.appendingPathComponent("Acme/2026/acme-launch")
        let meetings = project.appendingPathComponent(VaultMeetings.projectMeetingsSubpath)
        let kb = root.appendingPathComponent("Studio")
        let inbox = kb.appendingPathComponent("meetings")
        try fm.createDirectory(at: meetings, withIntermediateDirectories: true)
        try fm.createDirectory(at: inbox, withIntermediateDirectories: true)
        try "# Status\n".write(to: project.appendingPathComponent("00-status.md"), atomically: true, encoding: .utf8)
        try "---\ntitle: \"Acme briefing\"\nprojects:\n  - acme-launch\n---\n\n## Summary\nThe brief for the launch.\n"
            .write(to: meetings.appendingPathComponent("20261127-briefing-launch.md"), atomically: true, encoding: .utf8)
        try "---\ntitle: \"Acme briefing (unrouted)\"\nprojects:\n  - unsorted\nsuperseded_by: work/Acme/2026/acme-launch/07-fieldwork/transcripts/meeting/20261127-briefing-launch.md\n---\n\n## Summary\nSame call.\n"
            .write(to: inbox.appendingPathComponent("20261127-briefing-acme-launch.md"), atomically: true, encoding: .utf8)
        try "---\ntitle: \"Team weekly\"\nprojects:\n  - unsorted\n---\n\n## Summary\nWeekly status.\n"
            .write(to: inbox.appendingPathComponent("20261130-status-team-weekly.md"), atomically: true, encoding: .utf8)
        let roots = ProjectRoots.roots(config: ["project_roots": [root.path]])
        let now = ISO8601DateFormatter().date(from: "2026-11-30T12:00:00Z")!
        return (top, kb, roots, now)
    }

    func testScopedProjectListsTheNotesMeetingFiledThere() throws {
        let tree = try makeTree()
        defer { try? FileManager.default.removeItem(at: tree.top) }

        let found = VaultMeetings.recent(
            scopeRelativePath: "work/Acme/2026/acme-launch", limit: 6,
            databases: tree.kb, roots: tree.roots, now: tree.now)

        XCTAssertEqual(found.map(\.title), ["Acme briefing"])
        XCTAssertEqual(found.first?.relativePath,
                       "work/Acme/2026/acme-launch/07-fieldwork/transcripts/meeting/20261127-briefing-launch.md")
    }

    func testUnscopedListsProjectNotesAndSkipsSupersededInboxNotes() throws {
        let tree = try makeTree()
        defer { try? FileManager.default.removeItem(at: tree.top) }

        let found = VaultMeetings.recent(
            scopeRelativePath: nil, limit: 6, databases: tree.kb, roots: tree.roots, now: tree.now)

        XCTAssertEqual(found.map(\.title), ["Team weekly", "Acme briefing"])
    }

    func testSupersededNeedsAValueInTheFrontmatter() {
        XCTAssertTrue(VaultMeetings.isSuperseded("---\nsuperseded_by: work/a.md\n---\n"))
        XCTAssertFalse(VaultMeetings.isSuperseded("---\nsuperseded_by:\n---\n"))
        XCTAssertFalse(VaultMeetings.isSuperseded("---\nsuperseded_by: \"\"\n---\n"), "matches drive-meetings.py")
        XCTAssertFalse(VaultMeetings.isSuperseded("---\ntitle: x\n---\nsuperseded_by: work/a.md\n"))
        XCTAssertFalse(VaultMeetings.isSuperseded("superseded_by: work/a.md\n"))
    }
}
