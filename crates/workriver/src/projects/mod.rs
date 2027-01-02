//! `projects` (code.md 4.3): the project-level records and commands.
//!
//! It owns `machine`, `project`, `repository`, `todo`, `project_rules` (in [`rules`]) and
//! `schedule` (in [`schedules`]), all the project stream's (data.md 2 and 6.1). Its commands are
//! permissions.md W1-W3 with W2b to W2d, W5-W7, W18 and W18a, and W42 with `agents`. Its reads are
//! R1's open projects, R2, R2a, R2b, R3's machines, R21 and R28, and the reads other modules call
//! with their own unit or view.
//!
//! Every command resolves its target, authorizes it, then checks the state, in its one
//! unit; a refusal says which it was. Facts of records `projects` does not own (an open
//! line in a repository, whether a manager is closed) are asked of the caller as a function
//! of the same view.

mod rules;
mod schedules;
pub(crate) mod store;

pub use rules::{BRIEF_TEXT_MOST, BriefRules, Proposed, RulesPosts, TextRules, answer_rules, project_rules, propose_rules, save_rules};
pub(crate) use rules::{brief_rules, rules_audience, suggestions};
pub use schedules::{INSTRUCTION_MOST, SUGGESTION_MOST, SUGGESTIONS_MOST, ScheduleOrder, SchedulePosts, ScheduleProposed, answer_schedule, first_run, make_schedule, propose_schedule};
pub(crate) use schedules::{active_schedule, active_schedules, brief_schedules, change_schedule, first as first_due, project_schedules, project_suggestion, schedule_begun, schedule_next, schedule_sent, schedule_to_write, suggestion_state};
pub use store::{AddedBy, Audience, Machine, MachineState, MergeYes, Model, Project, ProjectState, Repository, RepositoryState, Rules, RulesState, Schedule, ScheduleRule, ScheduleState, Size, Source, Suggested, Todo, TodoState};

use store::{Own, Port};

use std::path::{Path, PathBuf};

use workriver_unit::{Backend, Fault};

use crate::access::{Action, Caller, Error, Principal, Row, Target, Who, Why, authorize};
use crate::ids::{Fresh, IntentId, MachineId, MessageId, ProjectId, RepositoryId, TodoId};

/// `projects`' storage port, as a bound: every backend that implements the port has it. Its
/// methods are not reachable through it (code.md 4.5 item 2): each takes a witness whose
/// constructor is visible only inside `projects`, so neither a sibling module nor another crate
/// can make one.
///
/// ```compile_fail,E0277
/// // A generic caller holding the bound cannot make the witness a port method takes.
/// fn around<B: workriver::projects::ProjectsStore>(b: &B) {
///     b.watch(Default::default(), Box::new(|_| {}));
/// }
/// ```
///
/// ```compile_fail
/// // Nor can code outside implement the port: the trait with its methods has no name there.
/// struct Elsewhere;
/// impl workriver::projects::store::Port for Elsewhere {}
/// ```
pub trait ProjectsStore: Port {}

impl<B: Port> ProjectsStore for B {}

/// The witness every port call carries.
const O: Own = Own(());

/// What `node` tells `projects` of this machine.
pub struct Here {
    pub me: MachineId,
}

fn nonempty(what: &str, s: &str) -> Result<(), Error> {
    if workriver_chat::shows_nothing(s) { Err(Error::Invalid(Why::new("empty", format!("{what} is empty")).with("what", &what))) } else { Ok(()) }
}

fn model(what: &str, m: &Model) -> Result<(), Error> {
    nonempty(&format!("{what}'s harness"), &m.harness)?;
    if let Some(model) = &m.model {
        nonempty(&format!("{what}'s model"), model)?;
    }
    Ok(())
}

fn found<T>(what: &str, id: &impl std::fmt::Display, t: Option<T>) -> Result<T, Error> {
    t.ok_or_else(|| Error::Missing(Why::new("not_found", format!("{what} {id}")).with("what", &what).with("id", &id)))
}

// --- projects (W1, W2, W5, W6) ---

/// A project as `project add` makes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewProject {
    pub title: String,
    pub manager: Model,
    pub lead: Model,
}

/// W1 `project add`: the user, on this machine. The project has no repository yet;
/// `project repo add` gives it its list. Its manager's row is made in the same unit (`roles`,
/// data.md 6.1).
pub fn add_project<B: ProjectsStore>(b: &B, here: &Here, caller: &Caller<'_, B>, roles: &dyn Roles<B>, new: &NewProject) -> Result<ProjectId, Error> {
    b.write(|unit| {
        let p = &caller.principal(B::view(unit))?;
        authorize(p, Action::ProjectMake, &Target::none())?;
        nonempty("the title", &new.title)?;
        model("the manager", &new.manager)?;
        model("the teamlead", &new.lead)?;
        let project = Project {
            id: ProjectId::new(),
            title: new.title.clone(),
            state: ProjectState::Open,
            manager: new.manager.clone(),
            lead: new.lead.clone(),
            start_try: 0,
            merge_yes: MergeYes::default(),
        };
        b.insert_project(O, unit, &project)?;
        roles.project_made(unit, &project.id, &here.me)?;
        Ok(project.id)
    })
}

/// What `project edit` changes; a field left out stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectEdit {
    pub title: Option<String>,
    pub manager: Option<Model>,
    pub lead: Option<Model>,
    /// Whether a merge needs the user's yes.
    pub merge_yes: Option<MergeYes>,
}

/// W2 `project edit` (title, models, whether a merge needs the user's yes): the user; the
/// project not archived.
pub fn edit_project<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &ProjectId, edit: &ProjectEdit) -> Result<(), Error> {
    b.write(|unit| {
        let p = &caller.principal(B::view(unit))?;
        let mut project = found("project", id, b.project(O, B::view(unit), id)?)?;
        authorize(p, Action::ProjectEdit, &Target::project(id))?;
        if project.state == ProjectState::Archived {
            return Err(Error::Invalid(Why::new("projects.archived", format!("project {id} is archived")).with("project", &id)));
        }
        if let Some(title) = &edit.title {
            nonempty("the title", title)?;
            project.title = title.clone();
        }
        if let Some(m) = &edit.manager {
            model("the manager", m)?;
            project.manager = m.clone();
        }
        if let Some(m) = &edit.lead {
            model("the teamlead", m)?;
            project.lead = m.clone();
        }
        project.merge_yes = edit.merge_yes.unwrap_or(project.merge_yes);
        b.update_project(O, unit, &project)?;
        Ok(())
    })
}

/// W5 `project archive`: the user; the project open.
pub fn archive_project<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &ProjectId) -> Result<(), Error> {
    b.write(|unit| {
        let p = &caller.principal(B::view(unit))?;
        let mut project = found("project", id, b.project(O, B::view(unit), id)?)?;
        authorize(p, Action::ProjectArchive, &Target::project(id))?;
        if project.state != ProjectState::Open {
            return Err(Error::Invalid(Why::new("projects.not_open", format!("project {id} is not open")).with("project", &id)));
        }
        project.state = ProjectState::Archived;
        b.update_project(O, unit, &project)?;
        Ok(())
    })
}

/// W6 `project start-again`: the user; the project's manager is closed or stopped, as
/// `manager_ended` (the `agents` module's read, in this unit's view) says. Raises
/// `start_try`, which is what starts the manager again (X12).
pub fn start_manager_again<B: ProjectsStore>(
    b: &B,
    caller: &Caller<'_, B>,
    id: &ProjectId,
    manager_ended: impl Fn(&B::View<'_>) -> Result<bool, Error>,
) -> Result<i64, Error> {
    b.write(|unit| {
        let p = &caller.principal(B::view(unit))?;
        let mut project = found("project", id, b.project(O, B::view(unit), id)?)?;
        authorize(p, Action::ProjectStartManager, &Target::project(id))?;
        if !manager_ended(B::view(unit))? {
            return Err(Error::Invalid(Why::new("projects.manager_not_ended", format!("the manager of project {id} is neither closed nor stopped")).with("project", &id)));
        }
        project.start_try += 1;
        b.update_project(O, unit, &project)?;
        Ok(project.start_try)
    })
}

// --- repositories (W3) ---

/// Why `name` cannot name a repository (W3), if it cannot. A name is a directory under the
/// project's place on every machine, so it is checked as one against mistakes: the portable
/// file name characters only (letters, digits, `.`, `_`, `-`; not starting with `-`), not
/// `.` or `..`, short enough that `<name>.worktrees` is a file name, and, in any case, not
/// `.local` and not ending in `.worktrees`.
pub(crate) fn bad_name(name: &str) -> Option<String> {
    // The longest file name: the name and its `.worktrees` directory must both fit.
    const LONGEST: usize = 255;
    let lower = name.to_ascii_lowercase();
    if name.is_empty() || name == "." || name == ".." || name.starts_with('-') || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) {
        Some("it is not a plain directory name (letters, digits, `.`, `_`, `-`)".into())
    } else if name.len() + ".worktrees".len() > LONGEST {
        Some(format!("it is too long: its `.worktrees` directory would pass {LONGEST} bytes"))
    } else if lower == ".local" {
        Some("`.local` is the project's place for files not in git".into())
    } else if lower.ends_with(".worktrees") {
        Some("a name ending in `.worktrees` is a repository's worktrees place".into())
    } else {
        None
    }
}

/// Why `source` is not one W3 takes, if it is not: a remote is a URL with a scheme other
/// than `file`, or git's `host:path`; a path on one machine is a local source, absolute.
pub(crate) fn bad_source(source: &Source) -> Option<String> {
    match source {
        Source::Remote { url } => {
            let remote = match url.split_once("://") {
                Some((scheme, rest)) => !scheme.is_empty() && !scheme.eq_ignore_ascii_case("file") && scheme.bytes().all(|c| c.is_ascii_alphanumeric() || b"+.-".contains(&c)) && !rest.is_empty(),
                // git's scp-like form: a host before the first `:`, with no `/` in it.
                None => url.split_once(':').is_some_and(|(host, path)| !host.is_empty() && !host.contains('/') && !path.is_empty()),
            };
            (!remote || url.trim() != url).then(|| format!("{url:?} is a local path or no URL, not a remote source"))
        }
        Source::Local { path, .. } => (!Path::new(path).is_absolute()).then(|| format!("{path:?} is not an absolute path")),
    }
}

/// A source as W3 takes it, its local machine registered.
fn check_source<B: ProjectsStore>(b: &B, view: &B::View<'_>, source: &Source) -> Result<(), Error> {
    if let Some(why) = bad_source(source) {
        return Err(Error::Invalid(Why::new("projects.bad_source", why)));
    }
    match source {
        Source::Local { machine, .. } => registered(b, view, machine).map(drop),
        Source::Remote { .. } => Ok(()),
    }
}

/// What anything asked of a removed machine is answered.
pub(crate) fn removed(machine: &MachineId) -> Error {
    Error::Invalid(Why::new("projects.machine_removed", REMOVED).with("machine", machine))
}

pub(crate) const REMOVED: &str = "This machine was removed.";

/// The name of `machine` if it was removed.
pub(crate) fn removed_name<B: ProjectsStore>(b: &B, view: &B::View<'_>, machine: &MachineId) -> Result<Option<String>, Fault> {
    Ok(b.machine(O, view, machine)?.filter(|m| m.state == MachineState::Removed).map(|m| m.name))
}

/// Every machine's row, for a caller `views` authorized and for the notices' timer.
pub(crate) fn all_machines<B: ProjectsStore>(b: &B, view: &B::View<'_>) -> Result<Vec<Machine>, Fault> {
    b.machines(O, view)
}

pub(crate) fn never_connected<B: ProjectsStore>(b: &B, view: &B::View<'_>, machine: &MachineId) -> Result<bool, Fault> {
    Ok(b.machine(O, view, machine)?.is_some_and(|m| m.command_table.is_none()))
}

/// The name of `machine` and since when, while it is cut off.
pub(crate) fn cut_off<B: ProjectsStore>(b: &B, view: &B::View<'_>, machine: &MachineId) -> Result<Option<(String, std::time::SystemTime)>, Fault> {
    Ok(b.machine(O, view, machine)?.and_then(|m| m.cut_off().map(|since| (m.name, since))))
}

/// Whether `machine` is registered and not removed.
pub(crate) fn active<B: ProjectsStore>(b: &B, view: &B::View<'_>, machine: &MachineId) -> Result<bool, Fault> {
    Ok(b.machine(O, view, machine)?.is_some_and(|m| m.state == MachineState::Active))
}

pub(crate) fn registered<B: ProjectsStore>(b: &B, view: &B::View<'_>, machine: &MachineId) -> Result<Machine, Error> {
    match b.machine(O, view, machine)? {
        Some(m) if m.state == MachineState::Active => Ok(m),
        _ => Err(Error::Invalid(Why::new("projects.machine_not_registered", format!("machine {machine} is not registered")).with("machine", &machine))),
    }
}

/// W3 `project repo add`: the user; the name free in that project (never used there
/// before, in any case: two names that differ only in case are one directory on a
/// case-insensitive file system), and as [`bad_name`] says.
pub fn add_repository<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, project: &ProjectId, name: &str, source: &Source) -> Result<RepositoryId, Error> {
    b.write(|unit| {
        let p = &caller.principal(B::view(unit))?;
        let view = B::view(unit);
        found("project", project, b.project(O, view, project)?)?;
        authorize(p, Action::ProjectRepository, &Target::project(project))?;
        if let Some(why) = bad_name(name) {
            return Err(Error::Invalid(Why::new("projects.repository_name", format!("{name:?} cannot name a repository: {why}")).with("name", &name)));
        }
        if b.repositories(O, view, project)?.iter().any(|r| r.name.eq_ignore_ascii_case(name)) {
            return Err(Error::Invalid(Why::new("projects.repository_name_taken", format!("project {project} already has a repository named {name:?}, in some case")).with("name", &name)));
        }
        check_source(b, view, source)?;
        let repository = Repository { id: RepositoryId::new(), project: project.clone(), name: name.to_string(), source: source.clone(), state: RepositoryState::Active };
        b.insert_repository(O, unit, &repository)?;
        Ok(repository.id)
    })
}

/// A repository active and with no open line in it (`open_line`: the
/// `work` module's read, in this unit's view).
fn closable<B: ProjectsStore>(view: &B::View<'_>, r: &Repository, open_line: &impl Fn(&B::View<'_>, &RepositoryId) -> Result<bool, Fault>) -> Result<(), Error> {
    if r.state != RepositoryState::Active {
        return Err(Error::Invalid(Why::new("projects.repository_removed", format!("repository {} is removed", r.id)).with("repository", &r.id)));
    }
    if open_line(view, &r.id)? {
        return Err(Error::Invalid(Why::new("projects.repository_has_open_line", format!("a line in repository {} is open", r.id)).with("repository", &r.id)));
    }
    Ok(())
}

/// W3 `project repo edit`: the user changes a repository's source (its name is not
/// changed); no line in it is open. `leave`: `work`'s, for the lines in it, when the source is
/// another one.
pub fn edit_repository<B: ProjectsStore>(
    b: &B,
    caller: &Caller<'_, B>,
    id: &RepositoryId,
    source: &Source,
    open_line: impl Fn(&B::View<'_>, &RepositoryId) -> Result<bool, Fault>,
    leave: impl Fn(&mut B::Unit<'_>, &RepositoryId) -> Result<(), Fault>,
) -> Result<(), Error> {
    b.write(|unit| {
        let p = &caller.principal(B::view(unit))?;
        let view = B::view(unit);
        let mut r = found("repository", id, b.repository(O, view, id)?)?;
        authorize(p, Action::ProjectRepository, &Target::project(&r.project))?;
        closable::<B>(view, &r, &open_line)?;
        check_source(b, view, source)?;
        if r.source != *source {
            r.source = source.clone();
            leave(unit, id)?;
        }
        b.update_repository(O, unit, &r)?;
        Ok(())
    })
}

/// W3 `project repo remove`: the user; no line in it is open. The row stays, `removed`.
pub fn remove_repository<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &RepositoryId, open_line: impl Fn(&B::View<'_>, &RepositoryId) -> Result<bool, Fault>) -> Result<(), Error> {
    b.write(|unit| {
        let p = &caller.principal(B::view(unit))?;
        let view = B::view(unit);
        let mut r = found("repository", id, b.repository(O, view, id)?)?;
        authorize(p, Action::ProjectRepository, &Target::project(&r.project))?;
        closable::<B>(view, &r, &open_line)?;
        r.state = RepositoryState::Removed;
        b.update_repository(O, unit, &r)?;
        Ok(())
    })
}

/// Where a repository's code is on a machine (data.md 6.1; runtime.md 7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    /// The base: the fixed clone, fetched into and never worked in; or the local path.
    pub base: PathBuf,
    /// Where the teamlead makes its worktrees: `<repository name>.worktrees/` beside the
    /// project's clones, for a remote and a local path alike.
    pub worktrees: PathBuf,
}

/// A repository's places on machine `on`, whose folder of the project is `project`; none when it
/// cannot be used there (a local path of another machine).
pub fn places(project: &Path, r: &Repository, on: &MachineId) -> Option<Places> {
    let base = match &r.source {
        Source::Remote { .. } => project.join(&r.name),
        Source::Local { path, machine } if machine == on => PathBuf::from(path),
        Source::Local { .. } => return None,
    };
    Some(Places { base, worktrees: project.join(format!("{}.worktrees", r.name)) })
}

/// `<data>/repos/<project id>/`: a project's fixed place on a machine.
pub fn project_dir(data: &Path, project: &ProjectId) -> PathBuf {
    data.join("repos").join(project.as_str())
}

/// `<data>/repos/<project id>/.local/`: where a project's machine-local files not in git
/// are expected, by convention: the teamlead's brief says what it is for, and the service reads
/// nothing in it.
pub fn local_dir(data: &Path, project: &ProjectId) -> PathBuf {
    project_dir(data, project).join(".local")
}

/// `<data>/projects/<project id>/`: the manager's empty working directory.
pub fn manager_dir(data: &Path, project: &ProjectId) -> PathBuf {
    data.join("projects").join(project.as_str())
}

// --- machines (W7) ---

/// W33, before the request to the machine and again in X13's write.
pub(crate) fn check_harnesses<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, id: &MachineId) -> Result<(), Error> {
    authorize(&caller.principal(view)?, Action::HarnessDetect, &Target::none())?;
    on_card(b, view, id)
}

/// The machine of an act from its card: one removed meanwhile is said to be so.
pub(crate) fn on_card<B: ProjectsStore>(b: &B, view: &B::View<'_>, id: &MachineId) -> Result<(), Error> {
    if removed_name(b, view, id)?.is_some() { return Err(removed(id)) }
    registered(b, view, id).map(drop)
}

/// W7 `machine add`: the user registers a machine by a new id; an id registered once, removed
/// or not, is refused.
pub fn add_machine<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &MachineId, name: &str) -> Result<(), Error> {
    b.write(|unit| {
        let p = &caller.principal(B::view(unit))?;
        authorize(p, Action::MachineRegister, &Target::none())?;
        register(b, unit, id, name, false)
    })
}

fn register<B: ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, id: &MachineId, name: &str, local: bool) -> Result<(), Error> {
    nonempty("the machine's name", name)?;
    if b.machine(O, B::view(unit), id)?.is_some() {
        return Err(Error::Invalid(Why::new("projects.machine_registered", format!("machine {id} is registered already")).with("machine", &id)));
    }
    let machine = Machine { id: id.clone(), name: name.to_string(), local, state: MachineState::Active, command_table: None, service_start: None, heard_at: Some(crate::ids::now()), version: None };
    b.insert_machine(O, unit, &machine)?;
    Ok(())
}

/// Only the first start of the data service can register its own machine
/// (services.md 10). A matching name and id alone could be a W7 row.
pub fn local_machine<B: ProjectsStore>(b: &B, id: &MachineId, name: &str) -> Result<(), Error> {
    b.write(|unit| {
        let rows = b.machines(O, B::view(unit))?;
        if rows.is_empty() { return register(b, unit, id, name, true) }
        let refuse = |why| Error::Invalid(Why::new("projects.local_machine", why));
        let m = rows.iter().find(|m| &m.id == id)
            .ok_or_else(|| refuse("machine_id is not registered as the local machine"))?;
        if !m.local { return Err(refuse("machine_id belongs to another machine")) }
        if m.name != name { return Err(refuse("machine_name differs from the registered local name")) }
        let now = crate::ids::machine_now();
        for mut m in rows {
            if m.state == MachineState::Active && m.heard_at.is_none() {
                m.heard_at = Some(now);
                b.update_machine(O, unit, &m)?;
            }
        }
        Ok(())
    })
}

/// Read the last answer only for command processing, never for a list of machines.
pub(crate) fn last_command<B: ProjectsStore>(b: &B, view: &B::View<'_>, id: &MachineId) -> Result<(i64, Option<String>, Option<String>), Fault> {
    b.last_command(O, view, id)
}

/// The caller's unit commits the change and its answer together.
pub(crate) fn record_command<B: ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, id: &MachineId, seq: i64, mark: &str, outcome: &str) -> Result<(), Fault> {
    b.record_command(O, unit, id, seq, mark, outcome)
}

/// M1 (machines.md 3.3). A first opening claims its command table for good,
/// including after removal. Even a reconnect clears the cut time.
/// Returns true only when a previously handled machine start changed.
pub(crate) fn open_machine<B: ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, id: &MachineId, command_table: &str, start: &str, version: Option<&str>, defer: bool) -> Result<bool, Error> {
    let mut m = registered(b, B::view(unit), id)?;
    if let Some(known) = &m.command_table {
        if known != command_table {
            return Err(Error::Invalid(Why::new("projects.other_table", "this id belongs to another data directory")));
        }
    } else {
        if b.machines(O, B::view(unit))?.iter().any(|other| other.command_table.as_deref() == Some(command_table)) {
            return Err(Error::Invalid(Why::new("projects.table_used", "this data directory was another machine's: join with an empty one")));
        }
        m.command_table = Some(command_table.to_owned());
    }
    m.heard_at = None;
    m.version = version.map(str::to_owned);
    let restarted = m.service_start.as_deref().is_some_and(|last| last != start);
    if !defer || !restarted { m.service_start = Some(start.to_owned()); }
    b.update_machine(O, unit, &m)?;
    Ok(restarted)
}

/// Finish a start deferred during a pause. The connection can have ended since.
pub(crate) fn resume_machine<B: ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, id: &MachineId, start: String) -> Result<(), Error> {
    let mut m = registered(b, B::view(unit), id)?;
    m.service_start = Some(start);
    b.update_machine(O, unit, &m)?;
    Ok(())
}

pub(crate) fn disconnected<B: ProjectsStore + crate::access::AccessStore>(b: &B, id: &MachineId) -> Result<(), Error> {
    crate::access::reaching(b, |unit| {
        let mut m = found("machine", id, b.machine(O, B::view(unit), id)?)?;
        if m.state == MachineState::Active {
            m.heard_at = Some(crate::ids::machine_now());
            b.update_machine(O, unit, &m)?;
        }
        Ok(())
    })
}

/// W7 `machine remove`: the user; the row stays, `removed`. `me` is the machine this service
/// runs on: its own row cannot be removed (services.md 10). `end` writes in the same unit
/// what becomes of its work: `agents::remove_machine` is W7 whole.
pub(crate) fn remove_machine<B: ProjectsStore + crate::access::AccessStore>(b: &B, caller: &Caller<'_, B>, me: &MachineId, id: &MachineId, end: impl Fn(&mut B::Unit<'_>) -> Result<(), Error>) -> Result<(), Error> {
    crate::access::reaching(b, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let mut m = found("machine", id, b.machine(O, B::view(unit), id)?)?;
        authorize(p, Action::MachineRegister, &Target::none())?;
        if id == me {
            return Err(Error::Invalid(Why::new("projects.machine_here", format!("machine {id} is the one this service runs on")).with("machine", &id)));
        }
        if m.state != MachineState::Active {
            return Err(removed(id));
        }
        crate::access::removing(b, unit, id)?;
        end(unit)?;
        m.state = MachineState::Removed;
        b.update_machine(O, unit, &m)?;
        Ok(())
    })
}

// --- to-dos (W18, W18a) ---

/// What `todo add` makes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewTodo {
    pub title: String,
    /// A few sentences.
    pub text: String,
    pub size: Option<Size>,
}

/// What `todo edit` changes; a field left out stays. `size: Some(None)` takes the size away.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TodoEdit {
    pub title: Option<String>,
    pub text: Option<String>,
    pub size: Option<Option<Size>>,
}

/// Who adds or starts a to-do: the user, or the project's manager. Any other principal was
/// refused by `authorize` before this is asked.
fn added_by(p: &Principal<'_>) -> Result<AddedBy, Error> {
    match (p.who(), p.agent_id()) {
        (Who::User, _) => Ok(AddedBy::Human),
        (_, Some(a)) => Ok(AddedBy::Agent(a.clone())),
        _ => Err(Error::Fault(Fault::new(workriver_unit::FaultKind::Broken, "a to-do's author is neither the user nor an agent"))),
    }
}

/// The largest rank a request may set, either way (W11, W18): 2^52. The page reads every
/// rank exactly (a JavaScript number is exact up to 2^53), and appending at the end of an
/// order, one above the highest rank, has room for 2^52 appends before a rank leaves that
/// range: it never overflows.
pub const MOST_RANK: i64 = 1 << 52;

/// `rank` as W11 and W18 accept it: within [`MOST_RANK`] either way, or refused.
pub fn bounded_rank(row: &Row, rank: i64) -> Result<i64, Error> {
    if rank.unsigned_abs() > MOST_RANK.unsigned_abs() {
        return Err(Error::Invalid(Why::new("rank.out_of_range", format!("{row}: a rank is within {MOST_RANK} either way, not {rank}")).with("row", row.id).with("rank", &rank).with("most", &MOST_RANK)));
    }
    Ok(rank)
}

/// The number after `last`: a counter at its end is damage, never a panic.
fn after_last(last: Option<i64>, what: &str) -> Result<i64, Error> {
    last.unwrap_or(0).checked_add(1).ok_or_else(|| Error::Fault(Fault::new(workriver_unit::FaultKind::Broken, format!("{what} is at its end"))))
}

/// A to-do's place at the end of its project's open to-dos.
fn at_the_end<B: ProjectsStore>(b: &B, view: &B::View<'_>, project: &ProjectId) -> Result<i64, Error> {
    after_last(b.last_open_rank(O, view, project)?, "the to-dos' rank")
}

/// The state that every write of a to-do and of the rules shares: the project open.
fn project_open<B: ProjectsStore>(b: &B, view: &B::View<'_>, row: &Row, project: &ProjectId) -> Result<(), Error> {
    let proj = found("project", project, b.project(O, view, project)?)?;
    if proj.state != ProjectState::Open {
        return Err(Error::Invalid(Why::new("projects.not_open", format!("{row}: project {project} is not open")).with("row", row.id).with("project", &project)));
    }
    Ok(())
}

/// A to-do in `state`, or the refusal that it is not.
fn in_state(row: &Row, todo: &Todo, state: TodoState) -> Result<(), Error> {
    if todo.state == state {
        return Ok(());
    }
    let word = |s: TodoState| match s {
        TodoState::Open => "open",
        TodoState::Started => "started",
        TodoState::Archived => "archived",
    };
    Err(Error::Invalid(
        Why::new("projects.todo_state", format!("{row}: to-do {} is {}, not {}", todo.id, word(todo.state), word(state))).with("row", row.id).with("todo", &todo.id).with("state", &word(todo.state)),
    ))
}

/// W18 `todo add`: the user or the project's manager; the project open. The to-do goes at
/// the end of the project's open to-dos.
pub fn add_todo<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, project: &ProjectId, new: &NewTodo) -> Result<TodoId, Error> {
    caller.write(b, |unit| {
        let view = B::view(unit);
        let p = &caller.principal(view)?;
        found("project", project, b.project(O, view, project)?)?;
        let row = authorize(p, Action::TodoWrite, &Target::project(project))?;
        project_open(b, view, row, project)?;
        nonempty("the title", &new.title)?;
        let rank = at_the_end(b, view, project)?;
        let todo = Todo {
            id: TodoId::new(),
            project: project.clone(),
            title: new.title.clone(),
            text: new.text.clone(),
            size: new.size,
            rank,
            added_by: added_by(p)?,
            state: TodoState::Open,
            intent: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        b.insert_todo(O, unit, &todo)?;
        Ok(todo.id)
    })
}

/// One W18 write of a to-do that is here: binds, resolves, authorizes, checks that
/// its project is open, then `f` changes it (or says no) and it is written.
fn todo_write<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &TodoId, f: impl Fn(&B::View<'_>, &Row, &mut Todo) -> Result<(), Error>) -> Result<(), Error> {
    caller.write(b, |unit| {
        let view = B::view(unit);
        let p = &caller.principal(view)?;
        let mut todo = found("to-do", id, b.todo(O, view, id)?)?;
        let row = authorize(p, Action::TodoWrite, &Target::project(&todo.project))?;
        project_open(b, view, row, &todo.project)?;
        f(view, row, &mut todo)?;
        b.update_todo(O, unit, &todo)?;
        Ok(())
    })
}

/// W18 `todo edit` (title, text, size): the to-do `open`.
pub fn edit_todo<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &TodoId, edit: &TodoEdit) -> Result<(), Error> {
    todo_write(b, caller, id, |_, row, todo| {
        in_state(row, todo, TodoState::Open)?;
        if let Some(title) = &edit.title {
            nonempty("the title", title)?;
            todo.title = title.clone();
        }
        if let Some(text) = &edit.text {
            todo.text = text.clone();
        }
        if let Some(size) = edit.size {
            todo.size = size;
        }
        Ok(())
    })
}

/// W18 `todo rank`: the to-do `open`; the rank within [`MOST_RANK`].
pub fn rank_todo<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &TodoId, rank: i64) -> Result<(), Error> {
    todo_write(b, caller, id, |_, row, todo| {
        in_state(row, todo, TodoState::Open)?;
        todo.rank = bounded_rank(row, rank)?;
        Ok(())
    })
}

/// W18 `todo archive` (decision 132): the to-do `open`; it is kept, `archived`.
pub fn archive_todo<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &TodoId) -> Result<(), Error> {
    todo_write(b, caller, id, |_, row, todo| {
        in_state(row, todo, TodoState::Open)?;
        todo.state = TodoState::Archived;
        Ok(())
    })
}

/// W18 `todo restore` (decision 135): the to-do `archived`; it is `open` again, at the end of
/// the project's open to-dos.
pub fn restore_todo<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &TodoId) -> Result<(), Error> {
    todo_write(b, caller, id, |view, row, todo| {
        in_state(row, todo, TodoState::Archived)?;
        todo.rank = at_the_end(b, view, &todo.project)?;
        todo.state = TodoState::Open;
        Ok(())
    })
}

/// `agents`' part of W1, in `projects`' unit: the row of the project's manager, on the
/// project's machine (data.md 6.1). `agents` implements it.
pub trait Roles<B: Backend>: Send + Sync {
    fn project_made(&self, unit: &mut B::Unit<'_>, project: &ProjectId, machine: &MachineId) -> Result<(), Fault>;
}

/// What W18a writes of the records `projects` does not own, in its own unit: `node` gives it
/// (`work` makes the draft and posts the card through chat). Each refuses as its owner does.
pub trait TodoStarts<B: Backend>: Send + Sync {
    /// The intent as W8 makes it (`draft`, ranked at its project's end), with this title, goal
    /// and size: its id and its display number.
    fn draft(&self, unit: &mut B::Unit<'_>, project: &ProjectId, title: &str, goal: &str, size: Option<Size>) -> Result<(IntentId, i64), Error>;
    /// The record card of a started to-do (chat.md 7, decision 134): in the project's channel,
    /// written by workriver, with no recipient (no delivery, nobody prompted), showing the
    /// to-do. `text` is its one sentence.
    fn card(&self, unit: &mut B::Unit<'_>, project: &ProjectId, todo: &TodoId, text: &str) -> Result<MessageId, Error>;
}

/// What W18a made.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Started {
    pub intent: IntentId,
    /// The intent's display number.
    pub no: i64,
    pub card: MessageId,
}

/// W18a `todo start`: the user or the project's manager; the to-do `open` and W8's state
/// (the project open). **One unit** (data.md 6.1): the intent a draft with the to-do's title,
/// its text as the goal and its size; the to-do `started`, naming it; the record card in the
/// project channel, saying who started it (`<@human>` or `<@agent:ID>`, chat.md 2's
/// references). Whatever part is refused, nothing of it is written.
pub fn start_todo<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &TodoId, starts: &dyn TodoStarts<B>) -> Result<Started, Error> {
    caller.write(b, |unit| {
        let view = B::view(unit);
        let p = &caller.principal(view)?;
        let mut todo = found("to-do", id, b.todo(O, view, id)?)?;
        let row = authorize(p, Action::TodoStart, &Target::project(&todo.project))?;
        in_state(row, &todo, TodoState::Open)?;
        project_open(b, view, row, &todo.project)?;
        let who = match added_by(p)? {
            AddedBy::Human => "<@human>".to_string(),
            AddedBy::Agent(a) => format!("<@agent:{a}>"),
        };
        let (intent, no) = starts.draft(unit, &todo.project, &todo.title, &todo.text, todo.size)?;
        todo.state = TodoState::Started;
        todo.intent = Some(intent.clone());
        b.update_todo(O, unit, &todo)?;
        let text = format!("{who} started the to-do as intent {intent}.");
        let card = starts.card(unit, &todo.project, &todo.id, &text)?;
        Ok(Started { intent, no, card })
    })
}

// --- reads (R1, R2, R2a, R3, R21) ---
//
// Each takes the caller's view, so that a read across owners (the brief) is one snapshot,
// and binds the caller in it.

/// What R1 and R2 return of a project: title, state, model settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectView {
    pub id: ProjectId,
    pub title: String,
    pub state: ProjectState,
    pub manager: Model,
    pub lead: Model,
    pub merge_yes: MergeYes,
}

impl From<Project> for ProjectView {
    fn from(p: Project) -> ProjectView {
        ProjectView { id: p.id, title: p.title, state: p.state, manager: p.manager, lead: p.lead, merge_yes: p.merge_yes }
    }
}

/// R1, the projects of the sidebar: the open projects. The user only.
pub fn open_projects<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>) -> Result<Vec<ProjectView>, Error> {
    authorize(&caller.principal(view)?, Action::ReadSidebar, &Target::none())?;
    Ok(b.open_projects(O, view)?.into_iter().map(ProjectView::from).collect())
}

/// R2 a project: the user; its manager.
pub fn show_project<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, id: &ProjectId) -> Result<ProjectView, Error> {
    let p = caller.principal(view)?;
    let project = found("project", id, b.project(O, view, id)?)?;
    authorize(&p, Action::ReadProject, &Target::project(id))?;
    Ok(project.into())
}

/// R2a a project's repositories: the user; its manager; a teamlead or worker of an intent
/// of it.
pub fn repositories<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId) -> Result<Vec<Repository>, Error> {
    let p = caller.principal(view)?;
    found("project", project, b.project(O, view, project)?)?;
    authorize(&p, Action::ReadRepositories, &Target::project(project))?;
    Ok(b.repositories(O, view, project)?)
}

/// R3, its machines part: every registered machine (the harness rows are `agents`').
pub fn machines<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>) -> Result<Vec<Machine>, Error> {
    authorize(&caller.principal(view)?, Action::ReadMachines, &Target::none())?;
    Ok(b.machines(O, view)?)
}

/// R3 one machine (a write's receipt reads only the row it wrote).
pub fn show_machine<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, id: &MachineId) -> Result<Machine, Error> {
    authorize(&caller.principal(view)?, Action::ReadMachines, &Target::none())?;
    found("machine", id, b.machine(O, view, id)?)
}

/// R21's readers: the user; the project's manager.
fn todos_of<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId) -> Result<(), Error> {
    let p = caller.principal(view)?;
    found("project", project, b.project(O, view, project)?)?;
    authorize(&p, Action::ReadTodos, &Target::project(project))?;
    Ok(())
}

/// R21, the project's open to-dos and how many are archived (page.md 14.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenTodos {
    pub items: Vec<Todo>,
    pub archived: i64,
}

/// R21 a project's `open` to-dos in rank order (rank, then id), with the count of its
/// archived ones; the user; its manager.
pub fn open_todos<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId) -> Result<OpenTodos, Error> {
    todos_of(b, view, caller, project)?;
    Ok(OpenTodos { items: b.open_todos(O, view, project)?, archived: b.archived_count(O, view, project)? })
}

/// R21 a project's `archived` to-dos, newest first (decision 135); the user; its manager.
pub fn archived_todos<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId) -> Result<Vec<Todo>, Error> {
    todos_of(b, view, caller, project)?;
    Ok(b.archived_todos(O, view, project)?)
}

/// R21 one to-do, in any state; the user; its project's manager.
pub fn show_todo<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, id: &TodoId) -> Result<Todo, Error> {
    let p = caller.principal(view)?;
    let todo = found("to-do", id, b.todo(O, view, id)?)?;
    authorize(&p, Action::ReadTodos, &Target::project(&todo.project))?;
    Ok(todo)
}

// --- reads for other modules, in their own unit or view ---

/// A project, for a module that has authorized its own row.
pub fn project<B: ProjectsStore>(b: &B, view: &B::View<'_>, id: &ProjectId) -> Result<Option<Project>, Fault> {
    b.project(O, view, id)
}

/// The open projects, for a module that has authorized its own row (`agents`' X12).
pub fn open_projects_here<B: ProjectsStore>(b: &B, view: &B::View<'_>) -> Result<Vec<Project>, Fault> {
    b.open_projects(O, view)
}

/// A repository, for a module that has authorized its own row (`line add` checks it is
/// active and, for a local path, on this machine).
pub fn repository<B: ProjectsStore>(b: &B, view: &B::View<'_>, id: &RepositoryId) -> Result<Option<Repository>, Fault> {
    b.repository(O, view, id)
}

/// A machine, for a module that has authorized its own row (`intent delegate` checks it is
/// registered and active).
pub fn machine<B: ProjectsStore>(b: &B, view: &B::View<'_>, id: &MachineId) -> Result<Option<Machine>, Fault> {
    b.machine(O, view, id)
}

/// The machine this service is on, for a module that has authorized its own row (a line's code
/// is read here, and a refusal of it names where).
pub(crate) fn here<B: ProjectsStore>(b: &B, view: &B::View<'_>) -> Result<Option<Machine>, Fault> {
    Ok(b.machines(O, view)?.into_iter().find(|m| m.local))
}

/// Calls `f` after every committed change to `projects`' records, outside the unit: `node`
/// connects the reactions and the page service once.
pub fn watch<B: ProjectsStore>(b: &B, f: Box<dyn Fn() + Send + Sync>) {
    b.watch(O, f)
}
