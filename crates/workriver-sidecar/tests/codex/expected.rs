//! What each case expects of each version it was measured on: the verdict of every point, by
//! case. The one place where a behaviour true only of some versions is said: a version's own
//! list. A version with no list is run and reported, not compared. Measured so far: 0.174.0.

use super::Verdict::{self, Found, NotFound, NotTriggered, Unknown};

/// The versions known, each with its list of (case, point, verdict).
pub const VERSIONS: &[(&str, &[(&str, &str, Verdict)])] = &[("0.174.0", V0_174_0)];

/// The points `case` expects of `version`, in order; `None` when the version is not known.
pub fn expected(version: &str, case: &str) -> Option<Vec<(&'static str, Verdict)>> {
    let (_, list) = VERSIONS.iter().find(|(v, _)| *v == version)?;
    Some(list.iter().filter(|(c, _, _)| *c == case).map(|(_, p, v)| (*p, *v)).collect())
}

/// What differs between what a case found and what it expects: each point expected and found
/// with another verdict, expected and not found at all, found and not expected.
pub fn compare(expected: &[(&str, Verdict)], found: &[(String, Verdict, String)]) -> Vec<String> {
    let mut d = Vec::new();
    for (p, v) in expected {
        match found.iter().find(|(q, _, _)| q == p) {
            Some((_, w, _)) if w != v => d.push(format!("{p}: expected {}, found {}", v.word(), w.word())),
            Some(_) => {}
            None => d.push(format!("{p}: expected {}, no such finding", v.word())),
        }
    }
    for (q, w, _) in found {
        if !expected.iter().any(|(p, _)| p == q) {
            d.push(format!("{q}: {} but not expected", w.word()));
        }
    }
    d
}

/// codex-cli 0.174.0: 110 points of 27 cases. A point marked "baseline only" has no
/// counter-frames (`every_case_can_fail`): what it records can change, but its verdict proves
/// nothing of the design.
const V0_174_0: &[(&str, &str, Verdict)] = &[
    ("m1_handshake_start_resume", "handshake userAgent", Found),
    ("m1_handshake_start_resume", "thread/start (user)", Found),
    ("m1_handshake_start_resume", "thread/start (auto_review)", Found),
    ("m1_handshake_start_resume", "thread/resume excludeTurns (user)", Found),
    ("m1_handshake_start_resume", "thread/resume excludeTurns (auto_review)", Found),
    ("m1_handshake_start_resume", "availableDecisions, experimentalApi true", Found),
    ("m1_handshake_start_resume", "availableDecisions, experimentalApi false", Found),
    ("m2_turn_naming_and_join", "which frame names a turn first, 20 turns", Found),
    ("m2_turn_naming_and_join", "write to echo, ms, 20 turns (scripted stream)", Found),
    ("m2_turn_naming_and_join", "a turn/start into a running turn: its reply names the running turn", Found),
    ("m3_streamed_items", "agent message: completed item holds its deltas byte for byte", Found),
    ("m3_streamed_items", "reasoning summary: completed item holds its deltas byte for byte", Found),
    ("m3_streamed_items", "reasoning text: completed item holds its deltas byte for byte", Found),
    ("m3_streamed_items", "command output: completed item holds its deltas byte for byte", Found),
    ("m3_streamed_items", "file change output: completed item holds its deltas byte for byte", NotTriggered),  // baseline only: detects change, proves nothing
    ("m3_streamed_items", "plan: completed item holds its deltas byte for byte", Found),
    ("m4_environment_in_the_replies", "thread/start's reply gives the environment back (the token)", NotFound),
    ("m4_environment_in_the_replies", "thread/resume's reply gives the environment back (the token)", NotFound),
    ("m4_environment_in_the_replies", "the token in any frame of the resumed app-server", NotFound),
    ("m5_codex_thread_id", "CODEX_THREAD_ID equals the session in a tool's process (start)", Found),
    ("m5_codex_thread_id", "CODEX_THREAD_ID equals the session in a tool's process (resume)", Found),
    ("m6_process_id", "processId is this system's id of one and the same process in every run", NotFound),
    ("m7_marker_on_an_mcp_server", "witness (start, forwarded): the marker in the server's environment", Found),
    ("m7_marker_on_an_mcp_server", "control (start, not forwarded): the marker in the server's environment", NotFound),
    ("m7_marker_on_an_mcp_server", "witness (resume, forwarded): the marker in the server's environment", Found),
    ("m7_marker_on_an_mcp_server", "control (resume, not forwarded): the marker in the server's environment", NotFound),
    ("m8_error_replies", "a question, an error", Found),
    ("m8_error_replies", "a question, an error: serverRequest/resolved", Found),
    ("m8_error_replies", "an MCP form, declined", Found),
    ("m8_error_replies", "an MCP form, declined: serverRequest/resolved", Found),
    ("m8_error_replies", "an MCP form, an error", Found),
    ("m8_error_replies", "an MCP form, an error: serverRequest/resolved", Found),
    ("m8_error_replies", "a tool the client registered, an error", Found),
    ("m8_error_replies", "a tool the client registered, an error: serverRequest/resolved", Unknown),
    ("m8_error_replies", "the token refresh", NotTriggered),  // baseline only: detects change, proves nothing
    ("m8_error_replies", "the attestation", NotTriggered),  // baseline only: detects change, proves nothing
    ("m8_error_replies", "the two legacy approvals", NotTriggered),  // baseline only: detects change, proves nothing
    ("m9_two_approvals_at_once", "both arrive before either is answered", Found),
    ("m9_two_approvals_at_once", "each resolved names its own", Found),
    ("m10_what_the_model_is_given", "after a start: a developer message has \"MEASURED-GUIDE-START\"", Found),
    ("m10_what_the_model_is_given", "after a start: the user message is the text, whole, once", Found),
    ("m10_what_the_model_is_given", "after a resume: the user message is the text, whole, once", Found),
    ("m10_what_the_model_is_given", "after a resume: the resume's developerInstructions reach the model", NotFound),
    ("m12_usage_limit", "the echo before the usage error", Found),
    ("m12_usage_limit", "account/rateLimits/read with no account", Found),
    ("m13_command_approval_answered", "probe: the options offered", Found),
    ("m13_command_approval_answered", "command, cancel", Found),
    ("m13_command_approval_answered", "command, accept", Found),
    ("m13_command_approval_answered", "command, acceptForSession", NotTriggered),  // baseline only: detects change, proves nothing
    ("m13_command_approval_answered", "command, acceptWithExecpolicyAmendment", Found),
    ("m13_command_approval_answered", "command, decline", NotTriggered),  // baseline only: detects change, proves nothing
    ("m14_file_approval_answered", "file, accept", Found),
    ("m14_file_approval_answered", "file, acceptForSession", Found),
    ("m14_file_approval_answered", "file, decline", Found),
    ("m14_file_approval_answered", "file, cancel", Found),
    ("m15_permissions_approval_answered", "permissions, grant for the turn", Found),
    ("m15_permissions_approval_answered", "permissions, grant for the session", Found),
    ("m15_permissions_approval_answered", "permissions, denial", Found),
    ("m16_amend_network", "applyNetworkPolicyAmendment offered", NotTriggered),  // baseline only: detects change, proves nothing
    ("m16_amend_network", "without a request, the sandbox kept the command off the network", Found),
    ("m17_unanswered_approvals", "command: through one window of silence", Unknown),
    ("m17_unanswered_approvals", "command: through a steer of its turn", Unknown),
    ("m17_unanswered_approvals", "file: through one window of silence", Unknown),
    ("m17_unanswered_approvals", "file: through a steer of its turn", Unknown),
    ("m17_unanswered_approvals", "permissions: through one window of silence", Unknown),
    ("m17_unanswered_approvals", "permissions: through a steer of its turn", Unknown),
    ("m18_answer_and_interrupt", "the answer first, eight runs", Found),
    ("m18_answer_and_interrupt", "the answer first, eight runs: the interrupt won every run", Found),
    ("m18_answer_and_interrupt", "the interrupt first, eight runs", Found),
    ("m18_answer_and_interrupt", "the interrupt first, eight runs: the interrupt won every run", Found),
    ("m19_tool_environment", "the five set, at a start", Found),
    ("m19_tool_environment", "the five set, at a resume", Found),
    ("m19_tool_environment", "control, nothing set, at a start: the four lost", Found),
    ("m19_tool_environment", "control, nothing set, at a resume: the four lost", Found),
    ("m20_retry_action", "the review denied", Found),
    ("m20_retry_action", "the assessment built as the terminal builds it", Found),
    ("m20_retry_action", "the model's next input, after one call: consents", Found),
    ("m20_retry_action", "the same call a second time", Found),
    ("m20_retry_action", "the model's next input, after two calls: consents", Found),
    ("m20_retry_action", "the notice's body sent unchanged", Found),
    ("m20_retry_action", "an unknown thread", Found),
    ("m21_review_timeout", "timedOut, the command failed, no request", Found),
    ("q0_question_without_the_feature", "Q0: request_user_input, the feature not set: no request", Found),
    ("q0_question_without_the_feature", "request_user_input_async, the feature not set: no request, the message", Found),
    ("q0_question_without_the_feature", "request_user_input_async, the feature set at the start: no request, the message", Found),
    ("q1_question_with_the_feature", "Q1 with choices", Found),
    ("q1_question_with_the_feature", "Q1 no choices (other)", NotTriggered),  // baseline only: detects change, proves nothing
    ("q1_question_with_the_feature", "Q1 secret (is_secret passed)", NotFound),
    ("q1_question_with_the_feature", "Q1 a blocking question", NotTriggered),  // baseline only: detects change, proves nothing
    ("q2_question_unanswered", "Q2 the question unanswered, one window", Unknown),
    ("q3_question_answered", "Q3 answered, run 1: the further work ran", Found),
    ("q3_question_answered", "Q3 answered, run 2: the further work ran", Found),
    ("q3_question_answered", "Q3 answered, run 3: the further work ran", Found),
    ("q3_question_answered", "Q3 control, interrupted with no answer: the further work did not run", Found),
    ("q3_question_answered", "Q3 a row of proof: text at the model, a frame in every answered run, absent from the control", NotFound),
    ("q4_question_answered_late", "Q4 (its Q2 run)", Unknown),
    ("q4_question_answered_late", "Q4 answered after the turn completed", Unknown),  // baseline only: detects change, proves nothing
    ("f0_question_feature_readable", "the feature's entry in the list", Found),
    ("f0_question_feature_readable", "F0 run 1 (file Some(true), None)", Found),
    ("f0_question_feature_readable", "F0 run 2 (file Some(false), None)", Found),
    ("f0_question_feature_readable", "F0 run 3 (file None, None)", Found),
    ("f0_question_feature_readable", "F0 run 4 (file Some(true), None, resumed)", Found),
    ("f0_question_feature_readable", "F0 run 5 (file Some(false), None, resumed)", Found),
    ("f0_question_feature_readable", "F0 run 6 (file Some(false), Profile(true))", NotTriggered),  // baseline only: detects change, proves nothing
    ("f0_question_feature_readable", "F0 run 7 (file Some(true), Profile(false))", NotTriggered),  // baseline only: detects change, proves nothing
    ("f0_question_feature_readable", "F0 run 8 (file Some(false), Project(true))", Found),
    ("f0_question_feature_readable", "F0 run 9 (file Some(true), Project(false))", Found),
    ("f0_question_feature_readable", "F0 run 10 (file None, StartConfig(true))", Found),
    ("f0_question_feature_readable", "F0 the one statement", Found),
    ("m11_largest_frame", "the largest frame of the run is within the line reader's bound", Found),
];
