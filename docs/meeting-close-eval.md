# Close the loop: replay benchmark

Result (2026-12-09): Ask passed 5, 7 and 5 of the 11 comparable cases; Recap passed 6, 4 and 6. Whole-call context with a single question passed 11, 11 and 10, but one reply invented a loose end. The same action with one grounding sentence passed all 33 development and 4 held-out cases with zero grounding flags. This is a synthetic evaluation, not a claim of perfect live accuracy. Use the palette's **Close the loop before hanging up** during a live client or team call.

The goal is to get the one clarification worth making before leaving a client or team call. The offline replay drives the shipped Ask and Recap actions and exports the actual text messages before the provider boundary. It uses only invented sessions, no microphone, provider, external tools or real project data. The scorer compares the text prompts, not the app's streaming latency or a tool-enabled answer.

```sh
mkdir -p .deriveddata/meeting-close
TEST_RUNNER_RTI_CLOSE_REPLAY_OUTPUT="$PWD/.deriveddata/meeting-close/requests.json" \
  xcodebuild -project RTI/RTI.xcodeproj -scheme RTI -configuration Debug \
    -destination 'platform=macOS' -derivedDataPath .deriveddata \
    -parallel-testing-enabled NO -only-testing:RTIRenderTests/MeetingCloseReplayTests test
python3 scripts/meeting-close-eval.py .deriveddata/meeting-close/requests.json
```

The offline check shows wire coverage, not answer quality. Each run of the optional live measure makes 24 short answer requests and 12 separate, label-blinded judge requests to DeepSeek Flash. The judge sees the same full captured transcript for both answers and a fixed scenario-specific answer key. It scores whether the answer helps the user make the right clarification without rereading and whether it is grounded. The first run of the live baseline uses three repeats (108 calls maximum, no retries). A provider or judge error yields no score and a partial receipt. The judge uses the same model as the answers in a separate request, so audit representative verdicts before trusting its score. Do not use it to score prose style.

With spend approved and `RTI_EVAL_DEEPSEEK_KEY` supplied from the approved secret store (never typed into shell history or saved to a file):

```sh
python3 scripts/meeting-close-eval.py .deriveddata/meeting-close/requests.json \
  --live --repeats 3 --receipt .deriveddata/meeting-close/baseline.jsonl
```

Each run counts answers that are both useful and grounded. The command's last line is the median Ask score, or the worst negative run if any run made unsupported claims (minus the affected case count). More useful answers cannot make up for an invented commitment. Keep the fixture, judge and reference fixed. A separately authored local holdout stays out of Git and out of the tuning loop. To export it, set `TEST_RUNNER_RTI_CLOSE_REPLAY_FIXTURE` to its absolute path, set a separate output path and pass the same fixture path to the scorer with `--fixture`. Approve the target and baseline noise before the first app change. Compare full context and a one-line close instruction separately before adopting either. No new action, background pass, or recording/persistence change is part of this benchmark commit.
