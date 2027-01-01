//! What each case expects of each version it was measured on: the verdict of every point, by
//! case. The one place where a behaviour true only of some versions is said: a version's own
//! list. In verify mode a version with no list fails every case. Collect mode reports
//! the verdicts without comparing them.

use super::Verdict::{self, Found, NotFound, NotTriggered, Unknown};
use Kind::{Baseline, Checked};

/// What a point of a version's list proves. `Checked`: counter-frames exist for it
/// (`every_case_can_fail`), so its verdict is shown to depend on what the binary did.
/// `Baseline`: none can be written (the behaviour cannot be provoked): baseline only, it
/// detects change and proves nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Checked,
    Baseline,
}

/// One point of a version's list: case, point, verdict, kind.
pub type Entry = (&'static str, &'static str, Verdict, Kind);

/// The 48 original cases gave the same 199 verdicts on all three versions.
/// Automatic compaction, the sentence after one, a message into a running turn, a resume with
/// another model, the guide after a resume and a compaction, a command that outlives its turn, and
/// a sub-agent beside the agent's turn were measured only on 0.179.0.
pub const VERSIONS: &[(&str, &[&[Entry]])] = &[
    ("0.174.0", &[V0_174_0]),
    ("0.177.4", &[V0_174_0]),
    ("0.179.0", &[V0_174_0, COMPACTION, REMINDER, INTO, RESUMED_MODEL, RESUMED_GUIDE, OUTLIVES, SUB_AGENT]),
];

const OUTLIVES: &[Entry] = &[
    ("m25_a_command_past_its_turn", "a turn that ends: its command's item completes later, by the same id and thread", Found, Checked),
    ("m25_a_command_past_its_turn", "a turn interrupted: its command's item completes later, by the same id and thread", Found, Checked),
];

const SUB_AGENT: &[Entry] = &[
    ("m26_a_sub_agent_beside_our_turn", "a sub-agent's frames come on our connection, each under its own thread and turn", Found, Checked),
    ("m26_a_sub_agent_beside_our_turn", "the sub-agent ends first: the agent works on, and a message that waits is written at its own end", Found, Checked),
    ("m26_a_sub_agent_beside_our_turn", "a stop beside the sub-agent's turn: our own turn ends, the sub-agent's runs on", Found, Checked),
    ("m26_a_sub_agent_beside_our_turn", "a stop after the sub-agent's end: our own turn ends", Found, Checked),
    ("m26_a_sub_agent_beside_our_turn", "the agent ends first: idle at its own end, the sub-agent's turn running on", Found, Checked),
    ("m26_a_sub_agent_beside_our_turn", "an approval inside a sub-agent: a card, under its thread and turn, and Codex takes the answer", Found, Checked),
    ("m26_a_sub_agent_beside_our_turn", "a sub-agent that ends while the agent is idle starts no turn of ours", Found, Checked),
    ("m26_a_sub_agent_beside_our_turn", "the automatic review sends nothing of a thread of its own", Found, Checked),
];

const COMPACTION: &[Entry] = &[
    ("compaction_at_the_automatic_limit", "automatic compaction in turn four, then another turn", Found, Checked),
];

const REMINDER: &[Entry] = &[
    ("t14_the_sentence_after_a_compaction", "T14 a thread started, compacted before a turn's first request: one turn/steer of its turn, and a later request of the turn holds the sentence", Found, Checked),
    ("t14_the_sentence_after_a_compaction", "T14 a thread started, compacted between two commands: one turn/steer of its turn, and a later request of the turn holds the sentence", Found, Checked),
    ("t14_the_sentence_after_a_compaction", "T14 a thread resumed, compacted before a turn's first request: one turn/steer of its turn, and a later request of the turn holds the sentence", Found, Checked),
    ("t14_the_sentence_after_a_compaction", "T14 a thread resumed, compacted between two commands: one turn/steer of its turn, and a later request of the turn holds the sentence", Found, Checked),
    ("t14_the_sentence_after_a_compaction", "T14 a turn that ended before the sentence: Codex refuses it, and the next message goes on as if nothing was written", Found, Checked),
];

const RESUMED_MODEL: &[Entry] = &[
    ("m23_a_resume_with_another_model", "a start's model is the one that runs", Found, Checked),
    ("m23_a_resume_with_another_model", "a resume that names another model runs that one", Found, Checked),
    ("m23_a_resume_with_another_model", "a resume that names none runs what the thread last ran", Found, Checked),
];

const RESUMED_GUIDE: &[Entry] = &[
    ("m24_the_guide_after_a_resume_and_a_compaction", "a resume with other developer instructions: until the compaction every request has the start's alone", Found, Checked),
    ("m24_the_guide_after_a_resume_and_a_compaction", "a resume with other developer instructions: after the compaction every request has the resume's alone", Found, Checked),
    ("m24_the_guide_after_a_resume_and_a_compaction", "a resume without developer instructions: until the compaction every request has the start's alone", Found, Checked),
    ("m24_the_guide_after_a_resume_and_a_compaction", "a resume without developer instructions: after the compaction no request has any", Found, Checked),
];

const INTO: &[Entry] = &[
    ("m22_a_message_into_a_running_turn", "a message while the model answers: the turn's next request has it, the running one not", Found, Checked),
    ("m22_a_message_into_a_running_turn", "its echo comes after all the running request said and before the next one says anything", Found, Checked),
    ("m22_a_message_into_a_running_turn", "the rest of what the model was saying is dropped", Found, Checked),
    ("m22_a_message_into_a_running_turn", "a message while the model sleeps: the sleep ends, the next request has both", Found, Checked),
    ("m22_a_message_into_a_running_turn", "a message while a command runs: the command runs to its end, the next request has both", Found, Checked),
    ("t13_a_message_asked_for_into_the_turn", "T13 the question itself is the effect of the message that began the turn", Found, Checked),
    ("t13_a_message_asked_for_into_the_turn", "T13 a message the agent asked for goes into its running turn, and is effect once, at the model's first item after its echo", Found, Checked),
];

/// The points `case` expects of `version`, in order; `None` when the version is not known.
pub fn expected(version: &str, case: &str) -> Option<Vec<(&'static str, Verdict)>> {
    let (_, list) = VERSIONS.iter().find(|(v, _)| *v == version)?;
    Some(list.iter().copied().flatten().filter(|(c, ..)| *c == case).map(|(_, p, v, _)| (*p, *v)).collect())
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

/// The original 48 scripted cases.
const V0_174_0: &[Entry] = &[
    ("m1_handshake_start_resume", "handshake userAgent", Found, Checked),
    ("m1_handshake_start_resume", "thread/start (user)", Found, Checked),
    ("m1_handshake_start_resume", "thread/start (auto_review)", Found, Checked),
    ("m1_handshake_start_resume", "thread/resume excludeTurns (user)", Found, Checked),
    ("m1_handshake_start_resume", "thread/resume excludeTurns (auto_review)", Found, Checked),
    ("m1_handshake_start_resume", "availableDecisions, experimentalApi true", Found, Checked),
    ("m1_handshake_start_resume", "availableDecisions, experimentalApi false", Found, Checked),
    ("m2_turn_naming_and_join", "which frame names a turn first, 20 turns", Found, Checked),
    ("m2_turn_naming_and_join", "write to echo, ms, 20 turns (scripted stream)", Found, Checked),
    ("m2_turn_naming_and_join", "a turn/start into a running turn: its reply names the running turn", Found, Checked),
    ("m3_streamed_items", "agent message: completed item holds its deltas byte for byte", Found, Checked),
    ("m3_streamed_items", "reasoning summary: completed item holds its deltas byte for byte", Found, Checked),
    ("m3_streamed_items", "reasoning text: completed item holds its deltas byte for byte", Found, Checked),
    ("m3_streamed_items", "command output: completed item holds its deltas byte for byte", Found, Checked),
    ("m3_streamed_items", "file change output: completed item holds its deltas byte for byte", NotTriggered, Baseline),
    ("m3_streamed_items", "plan: completed item holds its deltas byte for byte", Found, Checked),
    ("m4_environment_in_the_replies", "thread/start's reply gives the environment back (the token)", NotFound, Checked),
    ("m4_environment_in_the_replies", "thread/resume's reply gives the environment back (the token)", NotFound, Checked),
    ("m4_environment_in_the_replies", "the token in any frame of the resumed app-server", NotFound, Checked),
    ("m5_codex_thread_id", "CODEX_THREAD_ID equals the session in a tool's process (start)", Found, Checked),
    ("m5_codex_thread_id", "CODEX_THREAD_ID equals the session in a tool's process (resume)", Found, Checked),
    ("m6_process_id", "processId, run 0 (at once)", NotFound, Checked),
    ("m6_process_id", "processId, run 1 (at once)", NotFound, Checked),
    ("m6_process_id", "processId, run 2 (at once)", NotFound, Checked),
    ("m6_process_id", "processId, run 3 (at once)", NotFound, Checked),
    ("m6_process_id", "processId, run 4 (at once)", NotFound, Checked),
    ("m6_process_id", "processId, run 5 (after an approval)", NotFound, Checked),
    ("m6_process_id", "processId, run 6 (after an approval)", NotFound, Checked),
    ("m6_process_id", "processId, run 7 (after an approval)", NotFound, Checked),
    ("m6_process_id", "processId, run 8 (after an approval)", NotFound, Checked),
    ("m6_process_id", "processId, run 9 (after an approval)", NotFound, Checked),
    ("m7_marker_on_an_mcp_server", "witness (start, forwarded): the marker in the server's environment", Found, Checked),
    ("m7_marker_on_an_mcp_server", "control (start, not forwarded): the marker in the server's environment", NotFound, Checked),
    ("m7_marker_on_an_mcp_server", "witness (resume, forwarded): the marker in the server's environment", Found, Checked),
    ("m7_marker_on_an_mcp_server", "control (resume, not forwarded): the marker in the server's environment", NotFound, Checked),
    ("m8_error_replies", "a question, an error", Found, Checked),
    ("m8_error_replies", "a question, an error: serverRequest/resolved", Found, Checked),
    ("m8_error_replies", "an MCP form, declined", Found, Checked),
    ("m8_error_replies", "an MCP form, declined: serverRequest/resolved", Found, Checked),
    ("m8_error_replies", "an MCP form, an error", Found, Checked),
    ("m8_error_replies", "an MCP form, an error: serverRequest/resolved", Found, Checked),
    ("m8_error_replies", "a tool the client registered, an error", Found, Checked),
    ("m8_error_replies", "a tool the client registered, an error: serverRequest/resolved", Unknown, Checked),
    ("m9_two_approvals_at_once", "both arrive before either is answered", Found, Checked),
    ("m9_two_approvals_at_once", "each resolved names its own", Found, Checked),
    ("m10_what_the_model_is_given", "after a start: a developer message has \"MEASURED-GUIDE-START\"", Found, Checked),
    ("m10_what_the_model_is_given", "after a start: the user message is the text, whole, once", Found, Checked),
    ("m10_what_the_model_is_given", "after a resume: the user message is the text, whole, once", Found, Checked),
    ("m10_what_the_model_is_given", "after a resume: the resume's developerInstructions reach the model", NotFound, Checked),
    ("m12_usage_limit", "the echo before the usage error", Found, Checked),
    ("m12_usage_limit", "account/rateLimits/read with no account", Found, Checked),
    ("m13_command_approval_answered", "probe: the options offered", Found, Checked),
    ("m13_command_approval_answered", "command, cancel", Found, Checked),
    ("m13_command_approval_answered", "command, accept", Found, Checked),
    ("m13_command_approval_answered", "command, acceptForSession", NotTriggered, Baseline),
    ("m13_command_approval_answered", "command, acceptWithExecpolicyAmendment", Found, Checked),
    ("m13_command_approval_answered", "command, decline", NotTriggered, Baseline),
    ("m14_file_approval_answered", "file, accept", Found, Checked),
    ("m14_file_approval_answered", "file, acceptForSession", Found, Checked),
    ("m14_file_approval_answered", "file, decline", Found, Checked),
    ("m14_file_approval_answered", "file, cancel", Found, Checked),
    ("m15_permissions_approval_answered", "permissions, grant for the turn", Found, Checked),
    ("m15_permissions_approval_answered", "permissions, grant for the session", Found, Checked),
    ("m15_permissions_approval_answered", "permissions, denial", Found, Checked),
    ("m16_amend_network", "applyNetworkPolicyAmendment offered", NotTriggered, Baseline),
    ("m16_amend_network", "without a request, the sandbox kept the command off the network", Found, Checked),
    ("m17_unanswered_approvals", "command: through one window of silence", Unknown, Checked),
    ("m17_unanswered_approvals", "command: through a steer of its turn", Unknown, Checked),
    ("m17_unanswered_approvals", "file: through one window of silence", Unknown, Checked),
    ("m17_unanswered_approvals", "file: through a steer of its turn", Unknown, Checked),
    ("m17_unanswered_approvals", "permissions: through one window of silence", Unknown, Checked),
    ("m17_unanswered_approvals", "permissions: through a steer of its turn", Unknown, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 0: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 0: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 1: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 1: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 2: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 2: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 3: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 3: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 4: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 4: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 5: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 5: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 6: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 6: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 7: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the answer first, run 7: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 0: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 0: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 1: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 1: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 2: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 2: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 3: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 3: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 4: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 4: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 5: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 5: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 6: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 6: the interrupt won", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 7: one wins", Found, Checked),
    ("m18_answer_and_interrupt", "the interrupt first, run 7: the interrupt won", Found, Checked),
    ("m19_tool_environment", "the five set, at a start", Found, Checked),
    ("m19_tool_environment", "the five set, at a resume", Found, Checked),
    ("m19_tool_environment", "control, nothing set, at a start: the four lost", Found, Checked),
    ("m19_tool_environment", "control, nothing set, at a resume: the four lost", Found, Checked),
    ("m20_retry_action", "the review denied", Found, Checked),
    ("m20_retry_action", "the assessment built as the terminal builds it", Found, Checked),
    ("m20_retry_action", "the model's next input, after one call: consents", Found, Checked),
    ("m20_retry_action", "the same call a second time", Found, Checked),
    ("m20_retry_action", "the model's next input, after two calls: consents", Found, Checked),
    ("m20_retry_action", "the notice's body sent unchanged", Found, Checked),
    ("m20_retry_action", "an unknown thread", Found, Checked),
    ("m21_review_timeout", "timedOut, the command failed, no request", Found, Checked),
    ("q0_question_without_the_feature", "Q0: request_user_input, the feature not set: no request", Found, Checked),
    ("q0_question_without_the_feature", "request_user_input_async, the feature not set: no request, the message", Found, Checked),
    ("q0_question_without_the_feature", "request_user_input_async, the feature set at the start: no request, the message", Found, Checked),
    ("q1_question_with_the_feature", "Q1 with choices", Found, Checked),
    ("q1_question_with_the_feature", "Q1 no choices (other)", NotTriggered, Baseline),
    ("q1_question_with_the_feature", "Q1 secret (is_secret passed)", NotFound, Checked),
    ("q1_question_with_the_feature", "Q1 a blocking question", NotTriggered, Baseline),
    ("q2_question_unanswered", "Q2 the question unanswered, one window", Unknown, Checked),
    ("q3_question_answered", "Q3 answered, run 1: the further work ran", Found, Checked),
    ("q3_question_answered", "Q3 answered, run 2: the further work ran", Found, Checked),
    ("q3_question_answered", "Q3 answered, run 3: the further work ran", Found, Checked),
    ("q3_question_answered", "Q3 control, interrupted with no answer: the further work did not run", Found, Checked),
    ("q3_question_answered", "Q3 a row of proof: text at the model, a frame in every answered run, absent from the control", NotFound, Checked),
    ("q4_question_answered_late", "Q4 (its Q2 run)", Unknown, Checked),
    ("q4_question_answered_late", "Q4 answered after the turn completed", Unknown, Checked),
    ("f0_question_feature_readable", "the feature's entry in the list", Found, Checked),
    ("f0_question_feature_readable", "F0 run 1 (file Some(true), None)", Found, Checked),
    ("f0_question_feature_readable", "F0 run 2 (file Some(false), None)", Found, Checked),
    ("f0_question_feature_readable", "F0 run 3 (file None, None)", Found, Checked),
    ("f0_question_feature_readable", "F0 run 4 (file Some(true), None, resumed)", Found, Checked),
    ("f0_question_feature_readable", "F0 run 5 (file Some(false), None, resumed)", Found, Checked),
    ("f0_question_feature_readable", "F0 run 6 (file Some(false), Profile(true))", NotTriggered, Baseline),
    ("f0_question_feature_readable", "F0 run 7 (file Some(true), Profile(false))", NotTriggered, Baseline),
    ("f0_question_feature_readable", "F0 run 8 (file Some(false), Project(true))", Found, Checked),
    ("f0_question_feature_readable", "F0 run 9 (file Some(true), Project(false))", Found, Checked),
    ("f0_question_feature_readable", "F0 run 10 (file None, StartConfig(true))", Found, Checked),
    // The product's own cases (sidecar.md 14.1.3, commit 5): what the adapter and the core made
    // of the binary's frames.
    ("t1_start_and_resume", "T1 start: up on the thread Codex gave, with its model and version, the guide only for a start", Found, Checked),
    ("t1_start_and_resume", "T1 start: Codex reports the mode asked", Found, Checked),
    ("t1_start_and_resume", "T1 start: the tool's output has the five of the adapter's value", Found, Checked),
    ("t1_start_and_resume", "T1 resume: up on the thread Codex gave, with its model and version, the guide only for a start", Found, Checked),
    ("t1_start_and_resume", "T1 resume: Codex reports the mode asked", Found, Checked),
    ("t1_start_and_resume", "T1 resume: the tool's output has the five of the adapter's value", Found, Checked),
    ("t1_refused_start", "T1 a refused start: the launch fails with Codex's message, whole", Found, Checked),
    ("t2_prompt_confirmed_at_the_first", "T2 the message is effect once, at the model's first item, not at its reply or its echo", Found, Checked),
    ("t2_prompt_confirmed_at_the_first", "T2 the prompt's turn as Codex orders it: the reply to turn/start, turn/started, the echo, turn/completed", Found, Checked),
    ("t7_usage_limit", "T7 unusable quota before the turn's end, at the usage error", Found, Checked),
    ("t7_usage_limit", "T7 a refused read gives no usable, and the next minute reads again", Found, Checked),
    ("t7_usage_limit", "T7 the prompt's turn as Codex orders it: the reply to turn/start, turn/started, the echo, turn/completed", Found, Checked),
    ("t8_guide_before_a_prompt", "T8 after a start: the user message is the delivery's text, the guide a developer message", Found, Checked),
    ("t8_guide_before_a_prompt", "T8 after a resume: the user message is the new guide and then the delivery's text, once", Found, Checked),
    ("t8_guide_before_a_prompt", "T8 the prompt after its echo carries no guide", Found, Checked),
    ("t9_items_as_rows", "T9 each line the binary sent is the frame of one row, a delta of none", Found, Checked),
    ("t9_items_as_rows", "T9 the completed message and reasoning are rows with their text", Found, Checked),
    ("t9_items_as_rows", "T9 a command's tool rows have no pid, the completed one the whole output", Found, Checked),
    ("t9_items_as_rows", "T9 a command's delta rows are its output deltas", Found, Checked),
    ("a11_the_file_request_names_its_item", "A11 a file request names the item whose tool row holds the diff", Found, Checked),
    ("q5_q6_a_question", "Q5 a question as a form, the agent blocked, the answer written as Codex reads it", Found, Checked),
    ("q5_q6_a_question", "Q6 a question answered: settled at its write, the agent working while its turn goes on", Found, Checked),
    ("q5_q6_a_question", "Q6 the control: a question ended by our stop is withdrawn at Codex's resolved", Found, Checked),
    ("r2_refused_on_the_binary", "R2 an MCP form is declined in its own words", Found, Checked),
    ("r2_refused_on_the_binary", "R2 a registered tool's call is refused by an error", Found, Checked),
    ("d1_d2_a_denial_answered", "D1 a denial is a card: denied, one option, a limit, the command, the rationale, its item; not blocked", Found, Checked),
    ("d1_d2_a_denial_answered", "D2 the answer is one call, settled answered at its reply {}", Found, Checked),
    ("d5_a_review_that_timed_out", "D5 a review that timed out is a notice, no request", Found, Checked),
    ("d6_each_built_retry_on_the_binary", "D6 the retry the adapter builds for a denied command", Found, Checked),
    ("d6_each_built_retry_on_the_binary", "D6 the retry the adapter builds for a denied execve", Found, Checked),
    ("d6_each_built_retry_on_the_binary", "D6 the retry the adapter builds for a denied writeStdin", NotFound, Checked),
    ("d6_each_built_retry_on_the_binary", "D6 the retry the adapter builds for a denied applyPatch", Found, Checked),
    ("d6_each_built_retry_on_the_binary", "D6 the retry the adapter builds for a denied networkAccess", Found, Checked),
    ("d6_each_built_retry_on_the_binary", "D6 the retry the adapter builds for a denied mcpToolCall", Found, Checked),
    ("d6_each_built_retry_on_the_binary", "D6 the retry the adapter builds for a denied requestPermissions", Found, Checked),
    ("x1_a_message_on_the_whole_sidecar", "X1 a message on the whole sidecar: effect, turn_ended, idle; the tool has the agent's token and the sidecar's PATH", Found, Checked),
    ("x2_a_stop_and_a_close_mid_turn", "X2 a stop mid-turn: effect at its write, the turn's end Codex's interrupted", Found, Checked),
    ("x2_a_stop_and_a_close_mid_turn", "X2 a close mid-turn with a command running: its shell ended and listed so", Found, Checked),
    ("x3_a_killed_sidecar_resumed", "X3 a killed sidecar's session resumed: the old question not asked again, the new guide in one user message, the five", Found, Checked),
    ("x4_a_card_nobody_answers", "X4 a card nobody answers: open while the turn goes on, never blocked, withdrawn at its minute", Found, Checked),
    ("x5_an_answer_given_twice", "X5 an answer given twice, across a reconnection: one call, one consent", Found, Checked),
    ("x6_cannot_be_used_end_to_end", "X6 cannot be used, end to end: to do again, unusable before turn_ended, hello says it, a refused look starts nothing", Found, Checked),
    ("a8_two_open_answered_in_reverse", "A8 two open at once, answered in reverse: each reply and each settling its own", Found, Checked),
    ("a5_an_answer_and_a_stop", "A5 the answer first", Found, Checked),
    ("a5_an_answer_and_a_stop", "A5 the stop first", Found, Checked),
    ("a2_each_option_answered", "A1 a command approval offers what it lists, by workriver's ids, each payload as it came", Found, Checked),
    ("a2_each_option_answered", "A2 command, accept", Found, Checked),
    ("a2_each_option_answered", "A2 command, amend_exec_policy", Found, Checked),
    ("a2_each_option_answered", "A2 command, cancel", Found, Checked),
    ("a2_each_option_answered", "A2 file, accept", Found, Checked),
    ("a2_each_option_answered", "A2 file, accept_session", Found, Checked),
    ("a2_each_option_answered", "A2 file, decline", Found, Checked),
    ("a2_each_option_answered", "A2 file, cancel", Found, Checked),
    ("a2_each_option_answered", "A2 permissions, grant_turn", Found, Checked),
    ("a2_each_option_answered", "A2 permissions, grant_session", Found, Checked),
    ("a2_each_option_answered", "A2 permissions, deny", Found, Checked),
    ("m11_largest_frame", "the largest frame of the run is within the line reader's bound", Found, Checked),
];
