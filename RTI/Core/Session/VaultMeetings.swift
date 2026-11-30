import Foundation

/// Date-sorted access to a project's meetings and sessions — the recency-aware
/// half of vault retrieval. Semantic search (`VaultSearch`) answers "what do we
/// know about X"; it ranks by relevance and has no date dimension, so it cannot
/// answer "what happened last / most recently" — the relevant-but-old doc beats
/// the recent one (verified: a "last meeting" query returns a month-old kickoff,
/// not today's session). This fills that gap: it lists the project's meetings
/// and session notes newest-first, straight off disk — local, instant, no Neon,
/// no cold-start.
public enum VaultMeetings {
    public struct Meeting: Sendable {
        /// Sort key: `yyyymmddHHMM` parsed from the filename (HHMM = 0000 when
        /// the name carries only a date). Newest sorts highest.
        public let stamp: String
        public let displayDate: String   // yyyy-mm-dd
        public let title: String
        public let relativePath: String
        public let kind: String          // "meeting" | "session"
        /// A real content blurb — the Overview / summary / key-points text, not
        /// the file's meta-preamble. Generous (up to ~1600 chars) so the most
        /// recent meeting can be answered inline without a second lookup.
        public let summary: String

        public init(
            stamp: String,
            displayDate: String,
            title: String,
            relativePath: String,
            kind: String,
            summary: String
        ) {
            self.stamp = stamp
            self.displayDate = displayDate
            self.title = title
            self.relativePath = relativePath
            self.kind = kind
            self.summary = summary
        }
    }

    /// Where the `/meeting` skill files a routed project's notes, under a
    /// project folder laid out as `<root>/<client>/<year>/<project>/`.
    public static let projectMeetingsSubpath = "07-fieldwork/transcripts/meeting"

    /// The project's meetings + session notes, newest first. `scopeRelativePath`
    /// is the project directory under `databases/` (e.g. `projects/foo`) or a
    /// project-root path (`work/<client>/<year>/<project>`); when nil (no
    /// workstream set), falls back to the newest meeting notes across the
    /// whole vault and every project's meetings folder, so an unscoped "what
    /// was my meeting this morning" still answers instead of returning empty.
    public static func recent(scopeRelativePath: String?, limit: Int = 6) -> [Meeting] {
        recent(
            scopeRelativePath: scopeRelativePath,
            limit: limit,
            databases: VaultWorkstreamStore.databasesDir(),
            roots: ProjectRoots.roots()
        )
    }

    /// Testable core of `recent`: the knowledge base and the project roots
    /// are passed in. Notes marked `superseded_by:` are left out.
    public static func recent(
        scopeRelativePath: String?,
        limit: Int,
        databases dbs: URL?,
        roots: [ProjectRoots.Root],
        now: Date = Date()
    ) -> [Meeting] {
        guard let scope = scopeRelativePath, !scope.isEmpty else {
            return recentGlobal(under: dbs, roots: roots, now: now, limit: limit)
        }
        let slug = (scope as NSString).lastPathComponent
        var found: [Meeting] = []

        if let dbs {
            // 1) Meeting notes in databases/meetings linked to this project (the
            //    project slug appears in the note, normally in its `projects:` list).
            found += notes(in: dbs.appendingPathComponent("meetings", isDirectory: true), kind: "meeting",
                           path: { relativePath(of: $0, under: dbs) }, require: slug)

            // 2) The project's own session transcript notes (older vault layout).
            found += notes(in: dbs.appendingPathComponent(scope, isDirectory: true)
                                .appendingPathComponent("transcripts/notes", isDirectory: true),
                           kind: "session", path: { relativePath(of: $0, under: dbs) })
        }

        // 3) A project under a project root: the notes `/meeting` filed there.
        if let project = ProjectRoots.resolve(scope, roots: roots) {
            found += projectNotes(in: project, roots: roots)
        }

        return Array(found.sorted { $0.stamp > $1.stamp }.prefix(limit))
    }

    /// Format the recency list as the string the model sees.
    public static func recentFormatted(scopeRelativePath: String?, limit: Int = 6) -> String {
        let items = recent(scopeRelativePath: scopeRelativePath, limit: limit)
        let scoped = scopeRelativePath?.isEmpty == false
        guard !items.isEmpty else {
            return scoped
                ? "No meetings or session notes found for this project yet."
                : "No meetings found in the vault yet."
        }
        var out = scoped
            ? "This project's most recent meetings and sessions, newest first (the latest is #1):\n"
            : "No project is set for this meeting, so this is the vault's most recent meetings overall, newest first (the latest is #1). Pick a project on Prepare for a project-scoped list, or use search_vault for a topic-based lookup:\n"
        for (i, m) in items.enumerated() {
            out += "\n\(i + 1). \(m.title) — \(m.displayDate) (\(m.kind), \(m.relativePath))"
            // The most recent meeting gets its full summary so "what did we
            // discuss last time" is answerable from this one call; the rest get
            // a short preview (read_document on its path for the full content).
            if !m.summary.isEmpty {
                let blurb = i == 0 ? m.summary : (m.summary.count > 240 ? String(m.summary.prefix(240)) + "…" : m.summary)
                out += "\n   \(blurb)"
            }
        }
        out += "\n\nSorted by date — for \"the last/latest meeting\" use #1. For the full content of any entry, call read_document with its path."
        return out
    }

    // MARK: - Helpers

    /// Newest meeting notes across the whole vault, unfiltered by project —
    /// used when no workstream is set: `databases/meetings/` (the meetings
    /// inbox) plus the meetings folder of every project under a project root
    /// (this year and last, the same set Prepare lists).
    private static func recentGlobal(under dbs: URL?, roots: [ProjectRoots.Root], now: Date, limit: Int) -> [Meeting] {
        var found: [Meeting] = []
        if let dbs {
            found += notes(in: dbs.appendingPathComponent("meetings", isDirectory: true), kind: "meeting",
                           path: { relativePath(of: $0, under: dbs) })
        }
        for project in ProjectRoots.projects(roots: roots, now: now, knowledgeBase: dbs) {
            found += projectNotes(in: project.url, roots: roots)
        }
        return Array(found.sorted { $0.stamp > $1.stamp }.prefix(limit))
    }

    /// The `/meeting` notes filed in one project folder, shown to the model by
    /// their project-root path so `read_document` can open them.
    private static func projectNotes(in project: URL, roots: [ProjectRoots.Root]) -> [Meeting] {
        notes(in: project.appendingPathComponent(projectMeetingsSubpath, isDirectory: true), kind: "meeting",
              path: { ProjectRoots.displayPath(of: $0, roots: roots) ?? $0.lastPathComponent })
    }

    /// Dated `.md` notes in one folder. `require` keeps only notes that
    /// contain it. Superseded notes are skipped.
    private static func notes(in dir: URL, kind: String, path: (URL) -> String, require: String? = nil) -> [Meeting] {
        guard let urls = try? FileManager.default.contentsOfDirectory(
            at: dir, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles]) else { return [] }
        return urls.compactMap { url in
            guard url.pathExtension == "md",
                  let text = try? String(contentsOf: url, encoding: .utf8),
                  require.map({ text.contains($0) }) ?? true,
                  !isSuperseded(text) else { return nil }
            return make(url: url, relativePath: path(url), text: text, kind: kind)
        }
    }

    /// True when the note's frontmatter carries `superseded_by:`. The
    /// `/meeting` skill marks an unrouted inbox note this way once a routed
    /// note for the same call exists, so the call is listed once.
    public static func isSuperseded(_ text: String) -> Bool {
        let lines = text.components(separatedBy: .newlines)
        guard lines.first == "---" else { return false }
        for line in lines.dropFirst() {
            if line == "---" { return false }
            if line.lowercased().hasPrefix("superseded_by:"),
               !line.dropFirst("superseded_by:".count)
                   .trimmingCharacters(in: CharacterSet.whitespaces.union(CharacterSet(charactersIn: "\"'"))).isEmpty {
                return true
            }
        }
        return false
    }

    private static func make(url: URL, relativePath rel: String, text: String, kind: String) -> Meeting? {
        guard let stamp = parseStamp(url.lastPathComponent) else { return nil }
        return Meeting(
            stamp: stamp,
            displayDate: "\(stamp.prefix(4))-\(stamp.dropFirst(4).prefix(2))-\(stamp.dropFirst(6).prefix(2))",
            title: title(from: text, url: url),
            relativePath: rel,
            kind: kind,
            summary: summary(from: text, maxChars: 1600)
        )
    }

    /// `yyyymmddHHMM` from a filename carrying `20YYMMDD` and an optional `-HHMM`
    /// (e.g. `rti-session-20260622-1630.md` → `202606221630`; a date-only name →
    /// `…0000`). nil when the name has no date. Pure — unit-tested.
    public static func parseStamp(_ filename: String) -> String? {
        guard let dr = filename.range(of: "20[0-9]{6}", options: .regularExpression) else { return nil }
        let date = String(filename[dr])
        let rest = filename[dr.upperBound...]
        if let tr = rest.range(of: "[0-9]{4}", options: .regularExpression),
           rest[..<tr.lowerBound].allSatisfy({ !$0.isNumber }) {
            return date + String(rest[tr])
        }
        return date + "0000"
    }

    /// Frontmatter `title:`, else first `# heading`, else de-slugged filename.
    private static func title(from text: String, url: URL) -> String {
        let lines = text.components(separatedBy: .newlines)
        if lines.first == "---" {
            for line in lines.dropFirst() {
                if line == "---" { break }
                if line.lowercased().hasPrefix("title:") {
                    let v = line.dropFirst("title:".count)
                        .trimmingCharacters(in: .whitespaces)
                        .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
                    if !v.isEmpty { return v }
                }
            }
        }
        if let h = lines.first(where: { $0.hasPrefix("# ") }) {
            return String(h.dropFirst(2)).trimmingCharacters(in: .whitespaces)
        }
        return url.deletingPathExtension().lastPathComponent.replacingOccurrences(of: "-", with: " ")
    }

    /// A real content blurb — not the file's meta-preamble. Prefers the text
    /// under an Overview / Summary / Key-points / Takeaway heading (where the
    /// auto-generated meeting summary lives), skipping headings, fences, and the
    /// "use this as signal / analyze the transcript" disclaimer lines that open a
    /// field-notes file. Concatenated up to `maxChars`. Exposed for testing.
    public static func summary(from text: String, maxChars: Int) -> String {
        var lines = text.components(separatedBy: .newlines)
        if lines.first == "---", let end = lines.dropFirst().firstIndex(of: "---") {
            lines = Array(lines[(end + 1)...])
        }
        let metaCues = ["hypothesis layer", "evidence layer", "use this as signal",
                        "auto-generated", "generated notes", "the assistant's live flags"]
        func isMeta(_ s: String) -> Bool { let lo = s.lowercased(); return metaCues.contains { lo.contains($0) } }

        // Jump to the first summary-ish section heading, if any.
        var start = 0
        for (i, l) in lines.enumerated() where l.hasPrefix("#") {
            let lo = l.lowercased()
            if lo.contains("overview") || lo.contains("summary") || lo.contains("key point") || lo.contains("takeaway") {
                start = i + 1
                break
            }
        }
        var out = ""
        for raw in lines[start...] {
            let t = raw.trimmingCharacters(in: .whitespaces)
            if t.isEmpty || t.hasPrefix("```") || t == "---" || isMeta(t) { continue }
            let clean = t.replacingOccurrences(of: "#", with: "").replacingOccurrences(of: "*", with: "")
                .trimmingCharacters(in: .whitespaces)
            guard clean.count >= 4 else { continue }
            out += (out.isEmpty ? "" : " ") + clean
            if out.count >= maxChars { break }
        }
        return out.count > maxChars ? String(out.prefix(maxChars)) + "…" : out
    }

    private static func relativePath(of url: URL, under base: URL) -> String {
        let full = url.standardizedFileURL.path
        let basePath = base.standardizedFileURL.path + "/"
        return full.hasPrefix(basePath) ? String(full.dropFirst(basePath.count)) : url.lastPathComponent
    }
}
