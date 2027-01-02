CREATE TABLE account(
            id TEXT NOT NULL PRIMARY KEY CHECK(id='user'), created_at TEXT NOT NULL,
            name TEXT NOT NULL, password_hash TEXT NOT NULL);
CREATE TABLE agent(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, intent_id TEXT, role TEXT NOT NULL, machine_id TEXT, name TEXT NOT NULL, harness TEXT, model TEXT,
            dir TEXT, runs_model TEXT, runs_version TEXT, session TEXT, generation INTEGER NOT NULL, turn INTEGER NOT NULL,
            state TEXT NOT NULL, state_since TEXT NOT NULL, unusable_reason TEXT, unusable_since TEXT, started_by TEXT,
            closed_generation INTEGER, close_outcome TEXT, start_error TEXT, launch_try INTEGER, blind_task_id TEXT, ended_turn INTEGER, harness_error TEXT,
            up_since TEXT, short_runs INTEGER NOT NULL DEFAULT 0,
            CHECK (CASE WHEN generation = 0 THEN harness IS NULL AND dir IS NULL AND started_by IS NULL AND model IS NULL
                        ELSE harness IS NOT NULL AND dir IS NOT NULL AND started_by IS NOT NULL END),
            CHECK (CASE role WHEN 'manager' THEN intent_id IS NULL AND machine_id IS NOT NULL
                             WHEN 'teamlead' THEN intent_id IS NOT NULL AND (machine_id IS NULL) = (generation = 0)
                             ELSE intent_id IS NOT NULL AND machine_id IS NOT NULL AND generation > 0 END));
CREATE TABLE agent_position(agent_id TEXT NOT NULL PRIMARY KEY, generation INTEGER NOT NULL, file TEXT NOT NULL, seq INTEGER NOT NULL);
CREATE TABLE approval(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            agent_id TEXT NOT NULL, generation INTEGER NOT NULL, request INTEGER NOT NULL, turn INTEGER NOT NULL,
            source TEXT, kind TEXT NOT NULL, summary TEXT NOT NULL, why TEXT, why_kind TEXT,
            shape TEXT NOT NULL, offer TEXT NOT NULL, state TEXT NOT NULL, settled_how TEXT, card TEXT NOT NULL, cwd TEXT);
CREATE TABLE approval_answer(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            approval_id TEXT NOT NULL, option TEXT, answer TEXT);
CREATE TABLE attachment(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, owner TEXT NOT NULL, owner_id TEXT NOT NULL, no INTEGER NOT NULL,
            sha256 TEXT NOT NULL, name TEXT NOT NULL, mime TEXT NOT NULL, size INTEGER NOT NULL);
CREATE TABLE chat_read(
             project_id TEXT NOT NULL, intent_id TEXT NOT NULL, thread_root TEXT NOT NULL,
             created_at TEXT NOT NULL, updated_at TEXT NOT NULL, upto INTEGER NOT NULL,
             PRIMARY KEY (project_id, intent_id, thread_root));
CREATE TABLE commit_link(
            intent_id TEXT NOT NULL, hash TEXT NOT NULL, created_at TEXT NOT NULL, task_id TEXT NOT NULL, "by" TEXT NOT NULL, ended_at TEXT,
            PRIMARY KEY (intent_id, hash));
CREATE TABLE counter(name TEXT NOT NULL PRIMARY KEY, next INTEGER NOT NULL);
CREATE TABLE delivery(
             thing_id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
             kind TEXT NOT NULL, origin TEXT NOT NULL, by TEXT, agent_id TEXT NOT NULL,
             generation INTEGER, turn INTEGER, request INTEGER,
             order_no INTEGER NOT NULL, no INTEGER NOT NULL,
             state TEXT NOT NULL, reason TEXT, begun_at TEXT);
CREATE TABLE evidence(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL,
            task_id TEXT NOT NULL, agent_id TEXT NOT NULL, command TEXT NOT NULL, result TEXT NOT NULL, outcome TEXT);
CREATE TABLE finding(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            task_id TEXT NOT NULL, no INTEGER NOT NULL, level TEXT NOT NULL, text TEXT NOT NULL, state TEXT NOT NULL,
            decided_note TEXT, decided_by TEXT, decided_at TEXT, decided_before TEXT, impact TEXT NOT NULL, places TEXT NOT NULL, suggestion TEXT, external TEXT);
CREATE TABLE gate_answer(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            task_id TEXT NOT NULL, no INTEGER NOT NULL, result TEXT NOT NULL, option TEXT, text TEXT, progress TEXT NOT NULL, reason TEXT, message_id TEXT);
CREATE TABLE intent(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, no INTEGER NOT NULL, title TEXT NOT NULL, goal TEXT NOT NULL, state TEXT NOT NULL,
            rank INTEGER NOT NULL, machine_id TEXT, brief TEXT, lead_harness TEXT NOT NULL, lead_model TEXT,
            supersedes TEXT, split_from TEXT, start_try INTEGER NOT NULL, start_by TEXT, close_note TEXT,
            size TEXT, findings TEXT NOT NULL,
            CHECK (machine_id IS NOT NULL OR state NOT IN ('delegated', 'done')));
CREATE TABLE job(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            kind TEXT NOT NULL, state TEXT NOT NULL CHECK (state IN ('active', 'paused', 'deleted')),
            daily_at TEXT, zone TEXT, next_at TEXT, what TEXT NOT NULL,
            CHECK (kind <> 'backup' OR (daily_at IS NOT NULL AND zone IS NOT NULL)),
            CHECK ((next_at IS NOT NULL) = (state = 'active')));
CREATE TABLE job_run(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            job_id TEXT NOT NULL, no INTEGER NOT NULL, due_at TEXT NOT NULL,
            "by" TEXT NOT NULL CHECK ("by" IN ('time', 'user')), what TEXT NOT NULL,
            state TEXT NOT NULL CHECK (state IN ('waiting', 'running', 'done', 'failed')),
            begun_at TEXT, ended_at TEXT, said TEXT,
            UNIQUE (job_id, no),
            CHECK ((ended_at IS NOT NULL) = (state IN ('done', 'failed')) AND (said IS NOT NULL) = (ended_at IS NOT NULL)),
            CHECK (CASE state WHEN 'waiting' THEN begun_at IS NULL WHEN 'failed' THEN 1 ELSE begun_at IS NOT NULL END));
CREATE TABLE line(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, no INTEGER NOT NULL, title TEXT NOT NULL, repository_id TEXT NOT NULL,
            branch TEXT NOT NULL, base TEXT NOT NULL, worktree TEXT, state TEXT NOT NULL, handoff_message_id TEXT, purpose TEXT,
            ended_by TEXT, ended_at TEXT, ended_why TEXT, left_behind INTEGER NOT NULL DEFAULT 0);
CREATE TABLE machine(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            name TEXT NOT NULL, state TEXT NOT NULL, command_table TEXT, service_start TEXT, local INTEGER NOT NULL DEFAULT 0,
            command_seq INTEGER NOT NULL DEFAULT 0, command_mark TEXT, command_outcome TEXT, heard_at TEXT, version TEXT);
CREATE TABLE machine_harness(
            machine_id TEXT NOT NULL, harness TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            path TEXT, version TEXT, models TEXT, seen_at TEXT NOT NULL, passed_version TEXT, check_result TEXT, check_summary TEXT,
            checked_at TEXT, quota_seen_at TEXT,
            PRIMARY KEY (machine_id, harness));
CREATE TABLE manager_move(
            agent_id TEXT NOT NULL, next_generation INTEGER NOT NULL, old_machine_id TEXT NOT NULL,
            PRIMARY KEY(agent_id, next_generation));
CREATE TABLE merge_request(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            line_id TEXT NOT NULL, intent_id TEXT NOT NULL, project_id TEXT NOT NULL, repository_id TEXT NOT NULL,
            branch TEXT NOT NULL, head_sha TEXT NOT NULL, state TEXT NOT NULL);
CREATE TABLE merge_result(
            request_id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, repository_id TEXT NOT NULL,
            request_sha TEXT NOT NULL, outcome TEXT NOT NULL, merged_sha TEXT, how TEXT, note TEXT);
CREATE TABLE message(
             id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL,
             project_id TEXT NOT NULL, intent_id TEXT, thread_root TEXT,
             author TEXT NOT NULL,
             kind TEXT NOT NULL, text TEXT NOT NULL, record_kind TEXT, record_id TEXT,
             recipient TEXT, void_at TEXT,
             order_no INTEGER, pos INTEGER NOT NULL, draft TEXT, said TEXT,
             CHECK (order_no IS NOT NULL OR recipient IS NULL OR recipient = 'human'));
CREATE TABLE meta(key TEXT NOT NULL PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE note(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, task_id TEXT, finding_id TEXT, agent_id TEXT, text TEXT NOT NULL);
CREATE TABLE project(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            title TEXT NOT NULL, state TEXT NOT NULL,
            manager_harness TEXT NOT NULL, manager_model TEXT, lead_harness TEXT NOT NULL, lead_model TEXT,
            start_try INTEGER NOT NULL, merge_yes TEXT NOT NULL DEFAULT 'user' CHECK (merge_yes IN ('user', 'none')));
CREATE TABLE project_rules(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, audience TEXT NOT NULL CHECK (audience IN ('everyone', 'leads', 'manager')),
            no INTEGER NOT NULL, text TEXT NOT NULL,
            state TEXT NOT NULL CHECK (state IN ('proposed', 'in_force', 'past', 'declined', 'outdated')),
            agent_id TEXT, message_id TEXT,
            UNIQUE (project_id, audience, no),
            CHECK ((agent_id IS NULL) = (message_id IS NULL)));
CREATE TABLE question(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            agent_id TEXT NOT NULL, project_id TEXT NOT NULL, intent_id TEXT,
            state TEXT NOT NULL CHECK (state IN ('open', 'answered', 'settled')),
            opening INTEGER NOT NULL DEFAULT 1, answer TEXT,
            CHECK ((state = 'answered') = (answer IS NOT NULL)));
CREATE TABLE reminder(
            subject_id TEXT NOT NULL, kind TEXT NOT NULL, stage INTEGER NOT NULL, idle_since TEXT NOT NULL,
            created_at TEXT NOT NULL, PRIMARY KEY (subject_id, kind, stage, idle_since));
CREATE TABLE repository(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, name TEXT NOT NULL,
            source_kind TEXT NOT NULL, source TEXT NOT NULL, source_machine TEXT, state TEXT NOT NULL);
CREATE TABLE schedule(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, text TEXT NOT NULL,
            daily_at TEXT, zone TEXT, every_minutes INTEGER, counts_from TEXT,
            state TEXT NOT NULL CHECK (state IN ('active', 'paused', 'deleted', 'proposed', 'declined', 'outdated')),
            agent_id TEXT, message_id TEXT, next_at TEXT, last_message_id TEXT,
            CHECK ((daily_at IS NOT NULL AND zone IS NOT NULL AND every_minutes IS NULL)
                OR (daily_at IS NULL AND zone IS NULL AND typeof(every_minutes) = 'integer'
                    AND every_minutes BETWEEN 30 AND 1440 AND every_minutes % 30 = 0)),
            CHECK ((agent_id IS NULL) = (message_id IS NULL)),
            CHECK ((counts_from IS NULL) = (state IN ('proposed', 'declined', 'outdated'))),
            CHECK ((next_at IS NOT NULL) = (state = 'active')));
CREATE TABLE session(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, used_at TEXT NOT NULL,
            ended_at TEXT, end_reason TEXT);
CREATE TABLE sweep(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            machine_id TEXT NOT NULL, no INTEGER NOT NULL, processes TEXT NOT NULL, progress TEXT NOT NULL, result TEXT);
CREATE TABLE task(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, no INTEGER NOT NULL, line_id TEXT NOT NULL, kind TEXT NOT NULL, title TEXT NOT NULL,
            text TEXT NOT NULL, state TEXT NOT NULL, agent_id TEXT, blind INTEGER NOT NULL, thread_root TEXT NOT NULL,
            reviews TEXT, reviewed_sha TEXT, asked_harness TEXT, asked_model TEXT, ran_model TEXT,
            delivery_message_id TEXT, result TEXT, answer_id TEXT, card_message_id TEXT,
            subkind TEXT, made_by TEXT NOT NULL, started_at TEXT, delivered_at TEXT, counted TEXT,
            dropped_by TEXT, dropped_at TEXT, dropped_why TEXT, options TEXT, picked TEXT, blocks TEXT);
CREATE TABLE task_cause(
            task_id TEXT NOT NULL, no INTEGER NOT NULL, finding_id TEXT NOT NULL,
            PRIMARY KEY (task_id, no));
CREATE TABLE task_dep(
            task_id TEXT NOT NULL, after_id TEXT NOT NULL, main INTEGER NOT NULL, created_at TEXT NOT NULL,
            PRIMARY KEY (task_id, after_id));
CREATE TABLE task_input(
            task_id TEXT NOT NULL, output_id TEXT NOT NULL, created_at TEXT NOT NULL, use TEXT NOT NULL, ended_at TEXT,
            PRIMARY KEY (task_id, output_id));
CREATE TABLE task_output(
            message_id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, intent_id TEXT NOT NULL,
            doc INTEGER NOT NULL, version INTEGER NOT NULL, title TEXT NOT NULL, task_id TEXT NOT NULL, base_id TEXT,
            UNIQUE (intent_id, doc, version));
CREATE TABLE team(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, state TEXT NOT NULL, tried INTEGER NOT NULL,
            fail_reason TEXT, handoff_message_id TEXT);
CREATE TABLE todo(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, title TEXT NOT NULL, text TEXT NOT NULL, size TEXT,
            rank INTEGER NOT NULL, added_by TEXT NOT NULL, state TEXT NOT NULL, intent_id TEXT,
            CHECK ((state = 'started') = (intent_id IS NOT NULL)));
CREATE TABLE token(
            secret TEXT NOT NULL PRIMARY KEY,
            kind TEXT NOT NULL,
            agent_id TEXT,
            generation INTEGER,
            created_at TEXT NOT NULL,
            ended_at TEXT,
            end_reason TEXT);
CREATE INDEX agent_intent ON agent(intent_id, created_at, id);
CREATE UNIQUE INDEX agent_manager ON agent(project_id) WHERE role = 'manager';
CREATE INDEX agent_project ON agent(project_id, created_at, id);
CREATE INDEX agent_state ON agent(machine_id, state);
CREATE UNIQUE INDEX agent_teamlead ON agent(intent_id) WHERE role = 'teamlead';
CREATE INDEX approval_answer_of ON approval_answer(approval_id, id);
CREATE INDEX approval_pending ON approval(agent_id, id) WHERE state = 'pending';
CREATE UNIQUE INDEX approval_request ON approval(agent_id, generation, request);
CREATE UNIQUE INDEX attachment_owner ON attachment(owner_id, no);
CREATE INDEX attachment_sha256 ON attachment(sha256);
CREATE INDEX delivery_closes ON delivery(agent_id, generation) WHERE kind = 'close';
CREATE INDEX delivery_open ON delivery(agent_id) WHERE state IN ('waiting', 'begun');
CREATE INDEX delivery_user_orders ON delivery(agent_id, no) WHERE by = 'human' AND kind IN ('stop', 'close');
CREATE INDEX evidence_task ON evidence(task_id, id);
CREATE INDEX evidence_writer ON evidence(task_id, agent_id, id);
CREATE UNIQUE INDEX finding_task ON finding(task_id, no);
CREATE UNIQUE INDEX gate_answer_task ON gate_answer(task_id, no);
CREATE INDEX intent_machine ON intent(machine_id, state);
CREATE UNIQUE INDEX intent_no ON intent(project_id, no) WHERE supersedes IS NULL;
CREATE INDEX intent_project ON intent(project_id, no);
CREATE INDEX intent_rank ON intent(project_id, rank, no, id);
CREATE INDEX intent_split_from ON intent(split_from);
CREATE UNIQUE INDEX intent_supersedes ON intent(supersedes);
CREATE UNIQUE INDEX job_backup ON job(kind) WHERE kind = 'backup' AND state <> 'deleted';
CREATE UNIQUE INDEX job_run_open ON job_run(job_id) WHERE state IN ('waiting', 'running');
CREATE INDEX line_ended ON line(ended_at);
CREATE UNIQUE INDEX line_intent ON line(intent_id, no);
CREATE INDEX line_repository ON line(repository_id, state);
CREATE UNIQUE INDEX local_machine ON machine(local) WHERE local = 1;
CREATE INDEX merge_request_intent ON merge_request(intent_id, id);
CREATE INDEX merge_request_project ON merge_request(project_id, id);
CREATE UNIQUE INDEX message_draft ON message(author, draft) WHERE draft IS NOT NULL;
CREATE INDEX message_place ON message(project_id, intent_id, thread_root, pos);
CREATE UNIQUE INDEX message_pos ON message(project_id, ifnull(intent_id, ''), pos);
CREATE INDEX message_shown ON message(project_id, intent_id, thread_root, author, recipient) WHERE thread_root IS NOT NULL AND (author = 'human' OR recipient IS NULL OR recipient = 'human');
CREATE INDEX message_unread ON message(project_id, intent_id, thread_root, pos) WHERE recipient = 'human';
CREATE INDEX note_task ON note(task_id, id);
CREATE UNIQUE INDEX project_rules_in_force ON project_rules(project_id, audience) WHERE state = 'in_force';
CREATE UNIQUE INDEX project_rules_proposed ON project_rules(project_id, audience) WHERE state = 'proposed';
CREATE INDEX question_answer ON question(answer) WHERE answer IS NOT NULL;
CREATE INDEX question_open ON question(agent_id, id) WHERE state = 'open';
CREATE UNIQUE INDEX repository_name ON repository(project_id, name);
CREATE INDEX schedule_active ON schedule(next_at) WHERE state = 'active';
CREATE INDEX schedule_project ON schedule(project_id, state);
CREATE UNIQUE INDEX sweep_machine ON sweep(machine_id, no);
CREATE INDEX sweep_owed ON sweep(machine_id, no) WHERE progress = 'accepted';
CREATE INDEX task_agent ON task(agent_id, blind, state);
CREATE INDEX task_cause_finding ON task_cause(finding_id, task_id);
CREATE INDEX task_gate_waiting ON task(updated_at, id) WHERE kind = 'gate' AND state = 'waiting';
CREATE INDEX task_input_output ON task_input(output_id);
CREATE UNIQUE INDEX task_intent ON task(intent_id, no);
CREATE INDEX task_line ON task(line_id, kind, no, id);
CREATE INDEX task_output_task ON task_output(task_id);
CREATE INDEX task_reviewed ON task(line_id, reviewed_sha, state);
CREATE UNIQUE INDEX team_intent ON team(intent_id);
CREATE INDEX todo_open ON todo(project_id, rank, id) WHERE state = 'open';
CREATE INDEX todo_state ON todo(project_id, state, updated_at, id);
CREATE INDEX token_agent ON token(agent_id);
