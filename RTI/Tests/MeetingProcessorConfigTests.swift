import XCTest
import RTICore

/// The unattended `/meeting` run is opt-in and safe by default.
final class MeetingProcessorConfigTests: XCTestCase {
    func testProcessorIsOffByDefault() {
        XCTAssertFalse(MeetingProcessorConfig.isEnabled(config: [:]))
    }

    func testProcessorIsOffForANonBooleanValue() {
        XCTAssertFalse(MeetingProcessorConfig.isEnabled(config: ["auto_process": "true"]))
    }

    func testProcessorTurnsOnOnlyWhenAutoProcessIsTrue() {
        XCTAssertTrue(MeetingProcessorConfig.isEnabled(config: ["auto_process": true]))
        XCTAssertFalse(MeetingProcessorConfig.isEnabled(config: ["auto_process": false]))
    }

    func testPermissionModeDefaultsToAcceptEdits() {
        XCTAssertEqual(MeetingProcessorConfig.permissionArguments(config: [:]).prefix(2), ["--permission-mode", "acceptEdits"])
        XCTAssertFalse(MeetingProcessorConfig.permissionArguments(config: [:]).contains("--allowedTools"))
        XCTAssertFalse(MeetingProcessorConfig.permissionArguments(config: ["auto_process": true]).contains("--allowedTools"))
    }

    func testScopedToolsNeedAnExplicitOptIn() {
        let home = URL(fileURLWithPath: "/Users/test", isDirectory: true)
        let arguments = MeetingProcessorConfig.permissionArguments(
            config: ["auto_process_scoped_tools": true],
            home: home
        )

        XCTAssertEqual(Array(arguments.prefix(2)), ["--permission-mode", "acceptEdits"])
        XCTAssertTrue(arguments.contains("--allowedTools"))
        XCTAssertTrue(arguments.contains("Bash(/Users/test/.local/bin/openboard add *)"))
        XCTAssertFalse(arguments.contains { $0.hasPrefix("Bash(git ") })
        // The run writes no file in the memory repo any more, so it gets no
        // write access there.
        XCTAssertFalse(arguments.contains("/Users/test/memory"))
        XCTAssertFalse(
            MeetingProcessorConfig.permissionArguments(config: ["auto_process_scoped_tools": false], home: home)
                .contains("--allowedTools")
        )
    }

    func testPermissionsAreNeverSkippedAndNoBareBashIsAllowed() {
        let arguments = MeetingProcessorConfig.permissionArguments(
            config: ["auto_process_scoped_tools": true, "auto_process_yolo": true]
        )

        XCTAssertFalse(arguments.contains("--dangerously-skip-permissions"))
        XCTAssertFalse(arguments.contains("Bash"))
        XCTAssertTrue(arguments.filter { $0.hasPrefix("Bash(") }.allSatisfy { $0.hasSuffix(")") })
    }

    func testRunIgnoresUserSettingsAndMCPButKeepsTheSendGuard() throws {
        let home = URL(fileURLWithPath: "/Users/test", isDirectory: true)
        for config in [[:], ["auto_process_scoped_tools": true]] as [[String: Any]] {
            let arguments = MeetingProcessorConfig.permissionArguments(config: config, home: home)
            let sources = try XCTUnwrap(arguments.firstIndex(of: "--setting-sources"))
            XCTAssertEqual(arguments[sources + 1], "project,local")
            XCTAssertTrue(arguments.contains("--strict-mcp-config"))
            XCTAssertFalse(arguments.contains("--dangerously-skip-permissions"))
            let settings = try XCTUnwrap(arguments.firstIndex(of: "--settings"))
            let json = try XCTUnwrap(
                JSONSerialization.jsonObject(with: Data(arguments[settings + 1].utf8)) as? [String: Any]
            )
            XCTAssertEqual(Set(json.keys), ["hooks"])
            let hooks = try XCTUnwrap(json["hooks"] as? [String: Any])
            XCTAssertEqual(Set(hooks.keys), ["PreToolUse"])
            XCTAssertTrue(arguments[settings + 1].contains("python3 /Users/test/skills/_lib/guards/guard-send-gates.py"))
            let denied = try XCTUnwrap(arguments.firstIndex(of: "--disallowedTools"))
            XCTAssertEqual(
                Array(arguments[(denied + 1)...].prefix(8)),
                ["WebFetch", "WebSearch", "Bash(curl *)",
                 "Bash(rm *)", "Bash(rmdir *)", "Bash(mv *)", "Bash(sed *)", "Bash(touch *)"]
            )
        }
    }

    func testAllowedToolsExcludeScriptsReadersAndBareWrites() {
        let tools = MeetingProcessorConfig.allowedTools(home: URL(fileURLWithPath: "/Users/test"))

        XCTAssertEqual(
            tools,
            [
                "Read", "Glob", "Grep",
                "Bash(mkdir -p /Users/test/Documents/Work/*)", "Bash(ls *)",
                "Bash(/Users/test/.local/bin/openboard projects)",
                "Bash(/Users/test/.local/bin/openboard search *)",
                "Bash(/Users/test/.local/bin/openboard add *)",
                "Bash(~/.local/bin/openboard projects)",
                "Bash(~/.local/bin/openboard search *)",
                "Bash(~/.local/bin/openboard add *)",
            ]
        )
        XCTAssertFalse(tools.contains { $0.contains("python3") || $0.hasPrefix("Bash(cp") || $0.hasPrefix("Bash(cat") })
        XCTAssertFalse(tools.contains("Write") || tools.contains("Edit"))
    }

    /// Meeting actions go to OpenBoard, the one task store. The run used to
    /// commit them to lane files under the memory repo's `tasks` folder, a
    /// store that is retired: neither the prompt nor the allow list may name
    /// it, the memory repo or git again.
    func testPromptAndAllowListNameNoRetiredTaskStore() {
        let home = URL(fileURLWithPath: "/Users/test")
        let prompt = MeetingProcessorConfig.prompt(transcriptPath: "/t/x-transcript.txt", config: [:], home: home)
        let texts = [prompt, MeetingProcessorConfig.defaultPrompt(home: home)]
            + MeetingProcessorConfig.allowedTools(home: home)

        for retired in ["memory/tasks", "tasks/", "/memory", "{memory}", "git -C", "meeting-tasks"] {
            for text in texts {
                XCTAssertFalse(text.contains(retired), "names the retired task store (\(retired)): \(text)")
            }
        }
        XCTAssertFalse(prompt.components(separatedBy: "\n").contains { $0.hasPrefix("git ") })
        XCTAssertTrue(prompt.contains("/Users/test/.local/bin/openboard add "))
    }

    /// 2026-11-30: permission rules match the typed command, and two runs
    /// typed a path in another spelling, so their step-6 commands waited for
    /// an approval nobody could give. Every command line the prompt hands
    /// over must be on the allow list as typed.
    func testPromptOpenBoardCommandsAreAllAllowed() {
        let home = URL(fileURLWithPath: "/Users/test")
        let prompt = MeetingProcessorConfig.prompt(transcriptPath: "/t/x-transcript.txt", config: [:], home: home)
        let tools = MeetingProcessorConfig.allowedTools(home: home)
        let board = "/Users/test/.local/bin/openboard"
        let commandLines = prompt.components(separatedBy: "\n").filter { $0.hasPrefix(board + " ") }

        XCTAssertEqual(commandLines.count, 3)
        XCTAssertTrue(prompt.contains("/t/x-transcript.txt"))
        XCTAssertFalse(prompt.contains("{openboard}") || prompt.contains("{transcript}"))
        for line in commandLines {
            XCTAssertTrue(Self.isAllowed(line, by: tools), "not allowed: \(line)")
        }
        XCTAssertTrue(commandLines.contains { $0.hasPrefix(board + " add ") && $0.contains("--status todo") })
        for typed in [
            "\(board) add STACK 'Send the revised plan' --notes '/n/20261209-status-x.md' --status todo --label tristan",
            "\(board) add IC 'Book the room' --notes '/n/a.md' --status todo --label agent --due 2026-12-15",
            "\(board) search 'revised plan'",
            "~/.local/bin/openboard add STACK 'Send the revised plan' --notes '/n/a.md' --status todo --label tristan",
        ] {
            XCTAssertTrue(Self.isAllowed(typed, by: tools), "not allowed: \(typed)")
        }
    }

    /// The run is fed third-party speech: it may add a card, never change,
    /// close or remove one, never make a board, and never reach the command
    /// by a path the allow list does not spell.
    func testRunCannotChangeOrRemoveCards() {
        let tools = MeetingProcessorConfig.allowedTools(home: URL(fileURLWithPath: "/Users/test"))
        let board = "/Users/test/.local/bin/openboard"

        for typed in [
            "\(board) edit STACK-1 --status done",
            "\(board) done STACK-1",
            "\(board) move STACK-1 Done",
            "\(board) archive STACK-1",
            "\(board) delete STACK-1 --yes",
            "\(board) add-project 'New' --key NEW",
            "\(board) add-label STACK x",
            "\(board) projects --store /tmp/other.sqlite",
            "\(board) mcp",
            "openboard add STACK 'x'",
            "/tmp/openboard add STACK 'x'",
        ] {
            XCTAssertFalse(Self.isAllowed(typed, by: tools), "allowed: \(typed)")
        }
    }

    /// 2026-12-09 review: `--store <path>` opens any existing SQLite file
    /// and adds OpenBoard's tables to it, even on `search`. The allow rules
    /// end in ` *`, so the run could rewrite another app's database outside
    /// its folders. A deny rule must catch the flag in both spellings, and
    /// only there.
    func testRunCannotPointTheBoardAtAnotherStore() {
        let home = URL(fileURLWithPath: "/Users/test")
        let arguments = MeetingProcessorConfig.permissionArguments(config: ["auto_process_scoped_tools": true], home: home)
        guard let start = arguments.firstIndex(of: "--disallowedTools") else { return XCTFail("no deny list") }
        let denies = Array(arguments[(start + 1)...].prefix { !$0.hasPrefix("--") })
        let board = "/Users/test/.local/bin/openboard"

        for typed in [
            "\(board) search 'x' --store /Users/test/Library/other.sqlite",
            "\(board) add STACK 'x' --notes '/n/a.md' --store /tmp/o.sqlite --status todo",
            "~/.local/bin/openboard search x --store /tmp/o.sqlite",
            "~/.local/bin/openboard add STACK 'x' --store /tmp/o.sqlite",
        ] {
            XCTAssertTrue(Self.isDenied(typed, by: denies), "not denied: \(typed)")
        }
        for typed in [
            "\(board) add STACK 'Send the revised plan' --notes '/n/a.md' --status todo --label tristan",
            "\(board) search 'revised plan'",
            "\(board) projects",
        ] {
            XCTAssertFalse(Self.isDenied(typed, by: denies), "denied: \(typed)")
        }
    }

    /// A Bash deny rule as a glob over the whole typed command: `*` matches
    /// any text.
    private static func isDenied(_ command: String, by rules: [String]) -> Bool {
        rules.contains { rule in
            guard rule.hasPrefix("Bash("), rule.hasSuffix(")") else { return false }
            let parts = String(rule.dropFirst(5).dropLast()).components(separatedBy: "*")
                .map { NSRegularExpression.escapedPattern(for: $0) }
            return command.range(of: "^" + parts.joined(separator: ".*") + "$", options: .regularExpression) != nil
        }
    }

    /// Claude Code's Bash rule match, as far as these rules use it: a rule
    /// that ends in ` *` allows a command typed with that prefix, any other
    /// rule only the whole command.
    private static func isAllowed(_ command: String, by tools: [String]) -> Bool {
        tools.contains { rule in
            guard rule.hasPrefix("Bash("), rule.hasSuffix(")") else { return false }
            let pattern = String(rule.dropFirst(5).dropLast())
            if pattern.hasSuffix(" *") {
                return command.hasPrefix(String(pattern.dropLast()))
            }
            return command == pattern
        }
    }

    func testCustomPromptGetsTheTranscriptBoardAndMemoryPaths() {
        let home = URL(fileURLWithPath: "/Users/test")
        let prompt = MeetingProcessorConfig.prompt(
            transcriptPath: "/t/x.txt", config: ["auto_process_prompt": "{transcript} | {openboard} | {memory}"], home: home)
        XCTAssertEqual(prompt, "/t/x.txt | /Users/test/.local/bin/openboard | /Users/test/memory")
    }

    /// 2026-11-20: a client folder and the meetings inbox link into a synced
    /// drive, so the run could not write its notes there.
    func testLinkedWorkFoldersAreAddedOnce() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let fm = FileManager.default
        let home = root.appendingPathComponent("home")
        let work = home.appendingPathComponent("Documents/Work")
        let drive = root.appendingPathComponent("drive")
        for dir in [work.appendingPathComponent("Real/2026"), work.appendingPathComponent("Studio"),
                    drive.appendingPathComponent("Acme"), drive.appendingPathComponent("meetings")] {
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        }
        try fm.createSymbolicLink(at: work.appendingPathComponent("Acme"), withDestinationURL: drive.appendingPathComponent("Acme"))
        try fm.createSymbolicLink(at: work.appendingPathComponent("Studio/meetings"), withDestinationURL: drive.appendingPathComponent("meetings"))
        try fm.createSymbolicLink(at: work.appendingPathComponent("Acme2"), withDestinationURL: drive.appendingPathComponent("Acme"))
        try fm.createSymbolicLink(at: work.appendingPathComponent("gone"), withDestinationURL: drive.appendingPathComponent("missing"))

        let linked = MeetingProcessorConfig.linkedWorkFolders(home: home)
        XCTAssertEqual(Set(linked), [drive.appendingPathComponent("Acme").resolvingSymlinksInPath().path,
                                     drive.appendingPathComponent("meetings").resolvingSymlinksInPath().path])
        XCTAssertEqual(linked.count, 2)
        let arguments = MeetingProcessorConfig.permissionArguments(config: [:], home: home)
        for target in linked {
            XCTAssertTrue(zip(arguments, arguments.dropFirst()).contains { $0 == "--add-dir" && $1 == target }, target)
        }
    }

    func testWorkingDirectoryIsTheWorkTree() {
        XCTAssertEqual(
            MeetingProcessorConfig.workingDirectory(home: URL(fileURLWithPath: "/Users/test")).path,
            "/Users/test/Documents/Work"
        )
    }
}

/// The unattended run's exit status reaches the RTI log, never its transcript.
final class MeetingProcessorExitLogTests: XCTestCase {
    func testCleanExitLogsNothing() {
        XCTAssertNil(MeetingProcessorConfig.exitLogLine(name: "a.md", status: 0, reason: .exit))
    }

    func testNonZeroExitLogsOneLineWithStatusOnly() throws {
        let line = try XCTUnwrap(MeetingProcessorConfig.exitLogLine(name: "a.md", status: 2, reason: .exit))
        XCTAssertEqual(line, "meeting processor exited with status 2 for a.md")
        XCTAssertFalse(line.contains("\n"))
    }

    func testSignalTerminationIsLogged() throws {
        let line = try XCTUnwrap(MeetingProcessorConfig.exitLogLine(name: "a.md", status: 9, reason: .uncaughtSignal))
        XCTAssertEqual(line, "meeting processor killed by signal 9 for a.md")
    }
}
