import Foundation

/// Config policy for the unattended `/meeting` run that RTI can start with
/// `claude -p` after a session. Both switches default to off.
public enum MeetingProcessorConfig {
    /// The run is opt-in: `auto_process` must be `true` in the config file.
    /// Absent or any other value means off.
    public static func isEnabled(config: [String: Any]) -> Bool {
        !RTIBuildProfile.isBeta && ((config["auto_process"] as? Bool) ?? false)
    }

    /// Where the run starts: the work tree the `/meeting` skill files into.
    public static func workingDirectory(home: URL = FileManager.default.homeDirectoryForCurrentUser) -> URL {
        home.appendingPathComponent("Documents/Work", isDirectory: true)
    }

    /// Where the OpenBoard command lives, spelled both ways a run may type
    /// it: the full path the prompt gives, and the `~` form the skill's own
    /// text uses. A permission rule matches only the typed text.
    public static func openboardSpellings(home: URL = FileManager.default.homeDirectoryForCurrentUser) -> [String] {
        [home.appendingPathComponent(".local/bin/openboard").path, "~/.local/bin/openboard"]
    }

    /// What the run may do on the board: list the boards, search, add a card.
    /// It is fed third-party speech, so it never edits, moves, closes,
    /// archives or deletes a card and never makes a board or a label.
    public static let openboardCommands = ["projects", "search *", "add *"]

    /// What the `/meeting` skill needs and nothing more: read tools, mkdir
    /// under the work tree and ls, and the three OpenBoard commands that put
    /// a meeting's actions on the board. No git, no scripts, no cat or cp, no
    /// bare Write or Edit: file writes come from `acceptEdits`, which covers
    /// the working directory and `--add-dir` only.
    public static func allowedTools(home: URL = FileManager.default.homeDirectoryForCurrentUser) -> [String] {
        [
            "Read", "Glob", "Grep",
            "Bash(mkdir -p \(home.appendingPathComponent("Documents/Work").path)/*)", "Bash(ls *)",
        ] + openboardSpellings(home: home).flatMap { board in
            openboardCommands.map { "Bash(\(board) \($0))" }
        }
    }

    /// The run's prompt. `auto_process_prompt` in the config replaces the
    /// default; `{transcript}`, `{openboard}` and `{memory}` are filled in
    /// either way. The unattended rules live in the skill (its "Unattended
    /// runs" section), so the default only points there and hands over the
    /// exact step-6 commands. Permission rules match the typed command, so the
    /// run must type the OpenBoard path as `allowedTools` spells it; the skill
    /// cannot spell it for this Mac, so the prompt does (2026-11-30: two runs
    /// left their step-6 work undone because they typed another spelling).
    /// Actions went to lane files in the memory repo until 2026-12-09; that
    /// store is retired and the run no longer touches the repo.
    public static func prompt(
        transcriptPath: String,
        config: [String: Any],
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> String {
        let template = config["auto_process_prompt"] as? String ?? defaultPrompt(home: home)
        return template
            .replacingOccurrences(of: "{transcript}", with: transcriptPath)
            .replacingOccurrences(of: "{openboard}", with: openboardSpellings(home: home)[0])
            .replacingOccurrences(of: "{memory}", with: home.appendingPathComponent("memory").path)
    }

    public static func defaultPrompt(home: URL = FileManager.default.homeDirectoryForCurrentUser) -> String {
        let skill = home.appendingPathComponent("skills/meeting").path
        return """
        Read \(skill)/SKILL.md and its references/method.md, then follow that skill for this transcript: {transcript}

        This run is unattended: follow the skill's "Unattended runs" rules.

        For step 6, this run adds the OpenBoard cards itself. Type each command on one line, starting exactly as written. No other openboard command and no git command is allowed in this run:
        {openboard} projects
        {openboard} search '<words>'
        {openboard} add KEY '<task>' --notes '<note path>' --status todo --label LABEL
        Run projects once for the real board keys and labels. Search before each add: when a card for the same task is already there, add nothing and leave that card as it is. Put --due YYYY-MM-DD at the end only when a date was said. The title is a short task summary with no quoted speech, quote marks, apostrophes, $ or backticks. The notes hold only the note's path. If a command fails, go on: the note's Actions keep the task.
        """
    }

    /// One log line for a finished run, or nil on a clean exit. Carries the
    /// status only, never any of the run's output.
    public static func exitLogLine(name: String, status: Int32, reason: Process.TerminationReason) -> String? {
        if reason == .uncaughtSignal { return "meeting processor killed by signal \(status) for \(name)" }
        guard status != 0 else { return nil }
        return "meeting processor exited with status \(status) for \(name)"
    }

    /// Tools denied outright, on top of the allow list. `acceptEdits` also
    /// auto-approves file commands inside the working directory and
    /// `--add-dir`; an unattended run fed third-party speech must not delete,
    /// move or rewrite client files with them. `cp` stays: the skill copies
    /// the transcript into the project.
    public static let disallowedTools = [
        "WebFetch", "WebSearch", "Bash(curl *)",
        "Bash(rm *)", "Bash(rmdir *)", "Bash(mv *)", "Bash(sed *)", "Bash(touch *)",
    ]

    /// `--store <path>` opens any existing SQLite file and adds OpenBoard's
    /// tables to it, even on `search`; the run keeps to the default store.
    public static func openboardDenyRules(home: URL = FileManager.default.homeDirectoryForCurrentUser) -> [String] {
        openboardSpellings(home: home).map { "Bash(\($0) *--store*)" }
    }

    /// Inline settings for the run: only the send-guard hook, no allow rules.
    public static func guardSettings(home: URL = FileManager.default.homeDirectoryForCurrentUser) -> String {
        let guardPath = home.appendingPathComponent("skills/_lib/guards/guard-send-gates.py").path
        return "{\"hooks\":{\"PreToolUse\":[{\"matcher\":\"Bash\",\"hooks\":[{\"type\":\"command\","
            + "\"command\":\"python3 \(guardPath)\",\"timeout\":5}]}]}}"
    }

    /// Permission flags for the run. The mode is always `acceptEdits`, and
    /// the run never loads user settings (`project,local` only, from a
    /// working directory with no `.claude`), so the user's broad allow rules
    /// and MCP servers do not apply; only the send guard is added back.
    /// `auto_process_scoped_tools: true` also allows the scoped tool list
    /// above, without prompts. The run gets no write access to the memory
    /// repo. Permissions are never skipped.
    public static func permissionArguments(
        config: [String: Any],
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> [String] {
        var arguments = [
            "--permission-mode", "acceptEdits",
            "--setting-sources", "project,local",
            "--strict-mcp-config",
            "--settings", guardSettings(home: home),
            "--disallowedTools",
        ] + disallowedTools + openboardDenyRules(home: home)
        if (config["auto_process_scoped_tools"] as? Bool) ?? false {
            arguments += ["--allowedTools"] + allowedTools(home: home)
        }
        for target in linkedWorkFolders(home: home) {
            arguments += ["--add-dir", target]
        }
        return arguments
    }

    /// Where the work tree's linked folders really live. Claude Code checks a
    /// write against the resolved path, so a client folder or the meetings
    /// inbox that links into Google Drive is outside the working directory
    /// and every write there was refused (2026-11-18 and 11-19: two meeting
    /// notes left in a temporary folder). Links two levels deep count
    /// (`<client>`, `<client>/<folder>`); each target is named once.
    public static func linkedWorkFolders(home: URL = FileManager.default.homeDirectoryForCurrentUser) -> [String] {
        let fm = FileManager.default
        let work = workingDirectory(home: home)
        let workPath = work.resolvingSymlinksInPath().path
        var targets: [String] = []
        func visit(_ dir: URL, depth: Int) {
            guard let children = try? fm.contentsOfDirectory(
                at: dir, includingPropertiesForKeys: [.isSymbolicLinkKey, .isDirectoryKey], options: [.skipsHiddenFiles]
            ) else { return }
            for child in children.sorted(by: { $0.path < $1.path }) {
                let values = try? child.resourceValues(forKeys: [.isSymbolicLinkKey, .isDirectoryKey])
                if values?.isSymbolicLink == true {
                    let target = child.resolvingSymlinksInPath()
                    var isDir: ObjCBool = false
                    guard fm.fileExists(atPath: target.path, isDirectory: &isDir), isDir.boolValue,
                          !target.path.hasPrefix(workPath + "/"), !targets.contains(target.path) else { continue }
                    targets.append(target.path)
                } else if values?.isDirectory == true, depth < 2 {
                    visit(child, depth: depth + 1)
                }
            }
        }
        visit(work, depth: 1)
        return targets
    }
}
