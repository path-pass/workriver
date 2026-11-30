//! `projects` (code.md 4.3): the project-level records and commands.
//!
//! It owns `hub` (who the page machine is), `machine`, `project`, `repository`,
//! `project_machine` and `todo`, all the project stream's (data.md 2 and 6.1), and `route`,
//! local to this machine (data.md 6.3). Its commands are permissions.md W1-W7, W18 and L1;
//! the `hub` row of L2-L4 is written here when `sync` has decided that this machine takes
//! the role (sync.md 5.1 is `sync`'s); X24 remembers a manager the user closed. Its reads
//! are R1's open projects, R2, R2a, R3's machines and R21, and the reads other modules
//! call with their own unit or view.
//!
//! Every command resolves its target, authorizes it, then checks the state, in its one
//! unit; a refusal says which it was. Facts of records `projects` does not own (an open
//! line in a repository, whether a manager is closed) are asked of the caller as a function
//! of the same view.

pub mod sqlite;
mod store;

pub use store::{Approvals, How, Hub, Machine, MachineState, Model, Project, ProjectState, ProjectsChanged, ProjectsStore, Repository, RepositoryState, Route, Source, Todo, TodoState};

use std::path::{Path, PathBuf};

use workriver_unit::{Backend, Fault, Side};

use crate::access::{Action, Caller, Error, Row, Target, authorize};
use crate::ids::{Fresh, HubId, IntentId, MachineId, ProjectId, RepositoryId, TodoId};

/// The page machine as a machine remembers it: its number and its machine (sync.md 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageMachine {
    pub n: i64,
    pub machine: MachineId,
}

/// What `node` and `sync` tell `projects` of this machine.
pub struct Here<B: Backend> {
    pub me: MachineId,
    /// This machine's page service runs.
    pub service_runs: bool,
    /// The highest page machine this machine remembers having seen: `sync`'s read, made in
    /// the operation's own unit, so that a higher one remembered before it commits is seen.
    #[allow(clippy::type_complexity)]
    pub remembered: Box<dyn Fn(&B::View<'_>) -> Result<Option<PageMachine>, Fault> + Send + Sync>,
}

/// "Page machine, serving" (permissions.md section 2): this machine's page service runs,
/// and the newest `hub` row it has applied is the highest it remembers and names itself.
pub fn serving<B: ProjectsStore>(b: &B, view: &B::View<'_>, here: &Here<B>) -> Result<bool, Fault> {
    if !here.service_runs {
        return Ok(false);
    }
    let Some(h) = b.newest_hub(view)? else { return Ok(false) };
    Ok(h.machine == here.me && (here.remembered)(view)? == Some(PageMachine { n: h.n, machine: h.machine }))
}

/// The state every row of permissions.md section 3 shares, checked in the operation's unit
/// after `authorize`: every module that writes such a row calls this.
pub fn require_serving<B: ProjectsStore>(b: &B, view: &B::View<'_>, here: &Here<B>, row: &Row) -> Result<(), Error> {
    if row.needs_page_machine() && !serving(b, view, here)? {
        return Err(Error::Invalid(format!("{row}: only on the page machine while its page service runs")));
    }
    Ok(())
}

fn nonempty(what: &str, s: &str) -> Result<(), Error> {
    if s.trim().is_empty() { Err(Error::Invalid(format!("{what} is empty"))) } else { Ok(()) }
}

fn model(what: &str, m: &Model) -> Result<(), Error> {
    nonempty(&format!("{what}'s harness"), &m.harness)?;
    if let Some(model) = &m.model {
        nonempty(&format!("{what}'s model"), model)?;
    }
    Ok(())
}

fn found<T>(what: &str, id: &impl std::fmt::Display, t: Option<T>) -> Result<T, Error> {
    t.ok_or_else(|| Error::Missing(format!("{what} {id}")))
}

// --- projects (W1, W2, W5, W6, X24) ---

/// A project as `project add` makes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewProject {
    pub title: String,
    pub manager: Model,
    pub lead: Model,
    pub approvals: Approvals,
}

/// W1 `project add`: the user, on the page machine. The project has no repository yet;
/// `project repo add` gives it its list.
pub fn add_project<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, new: &NewProject) -> Result<ProjectId, Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let row = authorize(p, Action::ProjectMake, &Target::none())?;
        require_serving(b, B::view(unit), here, row)?;
        nonempty("the title", &new.title)?;
        model("the manager", &new.manager)?;
        model("the teamlead", &new.lead)?;
        let project = Project {
            id: ProjectId::new(),
            title: new.title.clone(),
            state: ProjectState::Open,
            manager: new.manager.clone(),
            lead: new.lead.clone(),
            approvals: new.approvals,
            start_try: 0,
            manager_closed_try: None,
        };
        b.insert_project(unit, &project)?;
        Ok(project.id)
    })
}

/// What `project edit` changes; a field left out stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectEdit {
    pub title: Option<String>,
    pub manager: Option<Model>,
    pub lead: Option<Model>,
    pub approvals: Option<Approvals>,
}

/// W2 `project edit` (title, models, approvals): the user; the project not archived.
pub fn edit_project<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, id: &ProjectId, edit: &ProjectEdit) -> Result<(), Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let mut project = found("project", id, b.project(B::view(unit), id)?)?;
        let row = authorize(p, Action::ProjectEdit, &Target::project(id))?;
        require_serving(b, B::view(unit), here, row)?;
        if project.state == ProjectState::Archived {
            return Err(Error::Invalid(format!("project {id} is archived")));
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
        if let Some(a) = edit.approvals {
            project.approvals = a;
        }
        b.update_project(unit, &project)?;
        Ok(())
    })
}

/// W5 `project archive`: the user; the project open.
pub fn archive_project<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, id: &ProjectId) -> Result<(), Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let mut project = found("project", id, b.project(B::view(unit), id)?)?;
        let row = authorize(p, Action::ProjectArchive, &Target::project(id))?;
        require_serving(b, B::view(unit), here, row)?;
        if project.state != ProjectState::Open {
            return Err(Error::Invalid(format!("project {id} is not open")));
        }
        project.state = ProjectState::Archived;
        b.update_project(unit, &project)?;
        Ok(())
    })
}

/// W6 `project start-again`: the user; the project's manager is closed or stopped, as
/// `manager_ended` (the `agents` module's read, in this unit's view) says. Raises
/// `start_try`, which is what starts the manager again (X12).
pub fn start_manager_again<B: ProjectsStore>(
    b: &B,
    here: &Here<B>,
    caller: &Caller<'_, B>,
    id: &ProjectId,
    manager_ended: impl Fn(&B::View<'_>) -> Result<bool, Fault>,
) -> Result<i64, Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let mut project = found("project", id, b.project(B::view(unit), id)?)?;
        let row = authorize(p, Action::ProjectStartManager, &Target::project(id))?;
        require_serving(b, B::view(unit), here, row)?;
        if !manager_ended(B::view(unit))? {
            return Err(Error::Invalid(format!("the manager of project {id} is neither closed nor stopped")));
        }
        project.start_try += 1;
        b.update_project(unit, &project)?;
        Ok(project.start_try)
    })
}

/// X24: remembers, in the project stream, that the user closed the project's manager at
/// `closed_try` (the project's `start_try` then; inputs.md 2.4). As workriver itself, on
/// the page machine while it serves.
pub fn remember_manager_closed<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, id: &ProjectId, closed_try: i64) -> Result<(), Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let mut project = found("project", id, b.project(B::view(unit), id)?)?;
        authorize(p, Action::RememberManagerClosed, &Target::project(id))?;
        if !serving(b, B::view(unit), here)? {
            return Err(Error::Invalid("X24: only on the page machine while its page service runs".into()));
        }
        if project.manager_closed_try.is_some_and(|t| t >= closed_try) {
            return Ok(());
        }
        project.manager_closed_try = Some(closed_try);
        b.update_project(unit, &project)?;
        Ok(())
    })
}

/// X12's predicate: the project's manager is to run unless the user closed it and has not
/// started it again (`manager_closed_try` not below `start_try`).
pub fn manager_wanted(project: &Project) -> bool {
    project.state == ProjectState::Open && project.manager_closed_try.is_none_or(|closed| closed < project.start_try)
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
        return Err(Error::Invalid(why));
    }
    match source {
        Source::Local { machine, .. } => registered(b, view, machine),
        Source::Remote { .. } => Ok(()),
    }
}

fn registered<B: ProjectsStore>(b: &B, view: &B::View<'_>, machine: &MachineId) -> Result<(), Error> {
    match b.machine(view, machine)? {
        Some(m) if m.state == MachineState::Active => Ok(()),
        _ => Err(Error::Invalid(format!("machine {machine} is not registered"))),
    }
}

/// W3 `project repo add`: the user; the name free in that project (never used there
/// before, in any case: two names that differ only in case are one directory on a
/// case-insensitive file system), and as [`bad_name`] says.
pub fn add_repository<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, project: &ProjectId, name: &str, source: &Source) -> Result<RepositoryId, Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let view = B::view(unit);
        found("project", project, b.project(view, project)?)?;
        let row = authorize(p, Action::ProjectRepository, &Target::project(project))?;
        require_serving(b, view, here, row)?;
        if let Some(why) = bad_name(name) {
            return Err(Error::Invalid(format!("{name:?} cannot name a repository: {why}")));
        }
        if b.repositories(view, project)?.iter().any(|r| r.name.eq_ignore_ascii_case(name)) {
            return Err(Error::Invalid(format!("project {project} already has a repository named {name:?}, in some case")));
        }
        check_source(b, view, source)?;
        let repository = Repository { id: RepositoryId::new(), project: project.clone(), name: name.to_string(), source: source.clone(), state: RepositoryState::Active };
        b.insert_repository(unit, &repository)?;
        Ok(repository.id)
    })
}

/// A repository active and with no open line in it, as synced here (`open_line`: the
/// `work` module's read, in this unit's view).
fn closable<B: ProjectsStore>(view: &B::View<'_>, r: &Repository, open_line: &impl Fn(&B::View<'_>, &RepositoryId) -> Result<bool, Fault>) -> Result<(), Error> {
    if r.state != RepositoryState::Active {
        return Err(Error::Invalid(format!("repository {} is removed", r.id)));
    }
    if open_line(view, &r.id)? {
        return Err(Error::Invalid(format!("a line in repository {} is open", r.id)));
    }
    Ok(())
}

/// W3 `project repo edit`: the user changes a repository's source (its name is not
/// changed); no line in it is open.
pub fn edit_repository<B: ProjectsStore>(
    b: &B,
    here: &Here<B>,
    caller: &Caller<'_, B>,
    id: &RepositoryId,
    source: &Source,
    open_line: impl Fn(&B::View<'_>, &RepositoryId) -> Result<bool, Fault>,
) -> Result<(), Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let view = B::view(unit);
        let mut r = found("repository", id, b.repository(view, id)?)?;
        let row = authorize(p, Action::ProjectRepository, &Target::project(&r.project))?;
        require_serving(b, view, here, row)?;
        closable::<B>(view, &r, &open_line)?;
        check_source(b, view, source)?;
        r.source = source.clone();
        b.update_repository(unit, &r)?;
        Ok(())
    })
}

/// W3 `project repo remove`: the user; no line in it is open. The row stays, `removed`.
pub fn remove_repository<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, id: &RepositoryId, open_line: impl Fn(&B::View<'_>, &RepositoryId) -> Result<bool, Fault>) -> Result<(), Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let view = B::view(unit);
        let mut r = found("repository", id, b.repository(view, id)?)?;
        let row = authorize(p, Action::ProjectRepository, &Target::project(&r.project))?;
        require_serving(b, view, here, row)?;
        closable::<B>(view, &r, &open_line)?;
        r.state = RepositoryState::Removed;
        b.update_repository(unit, &r)?;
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

/// A repository's places on machine `on`, under workriver's data directory `data`; none
/// when it cannot be used there (a local path of another machine).
pub fn places(data: &Path, r: &Repository, on: &MachineId) -> Option<Places> {
    let project = project_dir(data, &r.project);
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
/// are expected, by convention; nothing reads it.
pub fn local_dir(data: &Path, project: &ProjectId) -> PathBuf {
    project_dir(data, project).join(".local")
}

/// `<data>/projects/<project id>/`: the manager's empty working directory.
pub fn manager_dir(data: &Path, project: &ProjectId) -> PathBuf {
    data.join("projects").join(project.as_str())
}

// --- machines (W4, W7, L1) ---

/// W7 `machine add`: the user registers a machine by its id. A machine that was removed is
/// registered again.
pub fn add_machine<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, id: &MachineId, name: &str) -> Result<(), Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let row = authorize(p, Action::MachineRegister, &Target::none())?;
        require_serving(b, B::view(unit), here, row)?;
        nonempty("the machine's name", name)?;
        let machine = Machine { id: id.clone(), name: name.to_string(), state: MachineState::Active };
        match b.machine(B::view(unit), id)? {
            None => b.insert_machine(unit, &machine)?,
            Some(m) if m.state == MachineState::Removed => b.update_machine(unit, &machine)?,
            Some(_) => return Err(Error::Invalid(format!("machine {id} is registered already"))),
        }
        Ok(())
    })
}

/// W7 `machine remove`: the user; the row stays, `removed`.
pub fn remove_machine<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, id: &MachineId) -> Result<(), Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let mut m = found("machine", id, b.machine(B::view(unit), id)?)?;
        let row = authorize(p, Action::MachineRegister, &Target::none())?;
        require_serving(b, B::view(unit), here, row)?;
        if m.state != MachineState::Active {
            return Err(Error::Invalid(format!("machine {id} is removed")));
        }
        m.state = MachineState::Removed;
        b.update_machine(unit, &m)?;
        Ok(())
    })
}

/// W4 `project machine --approvals`: the user sets the approval mode of a project on one
/// machine, or clears it with none; the machine registered.
pub fn set_machine_approvals<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, project: &ProjectId, machine: &MachineId, approvals: Option<Approvals>) -> Result<(), Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let view = B::view(unit);
        found("project", project, b.project(view, project)?)?;
        let row = authorize(p, Action::ProjectMachineApprovals, &Target::project(project))?;
        require_serving(b, view, here, row)?;
        registered(b, view, machine)?;
        b.put_machine_approvals(unit, project, machine, approvals)?;
        Ok(())
    })
}

/// The approval mode an agent of `project` is started with on `machine`: that machine's for
/// the project when set, else the project's (runtime.md 9).
pub fn approvals_for<B: ProjectsStore>(b: &B, view: &B::View<'_>, project: &ProjectId, machine: &MachineId) -> Result<Approvals, Error> {
    let p = found("project", project, b.project(view, project)?)?;
    Ok(b.machine_approvals(view, project, machine)?.unwrap_or(p.approvals))
}

/// L1 `machine route`: the user, on this machine, sets how it reaches a machine known here.
/// A local record: this machine's side.
pub fn set_route<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, machine: &MachineId, ssh: &str) -> Result<(), Error> {
    b.write(&Side::Machine(here.me.clone()), |unit| {
        let p = &caller.principal(B::view(unit))?;
        authorize(p, Action::RouteSet, &Target::none())?;
        found("machine", machine, b.machine(B::view(unit), machine)?)?;
        nonempty("the ssh destination", ssh)?;
        b.put_route(unit, &Route { machine: machine.clone(), ssh: ssh.to_string() })?;
        Ok(())
    })
}

/// How this machine reaches `machine`, if a route is set (for `link`, in its view).
pub fn route<B: ProjectsStore>(b: &B, view: &B::View<'_>, machine: &MachineId) -> Result<Option<Route>, Fault> {
    b.route(view, machine)
}

// --- the page machine (L2-L4) ---

/// Writes the `hub` row by which this machine takes the page machine's role, with the next
/// number, once `sync` has found that it may (sync.md 5.1: L2 for `first` and `switch`, L3
/// for `emergency`, L4 for `keep`). `first` only when no row is here; any other only after
/// one. Returns the new number.
pub fn take_page_machine<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, how: How) -> Result<i64, Error> {
    let action = match how {
        How::First | How::Switch => Action::HubServe,
        How::Emergency => Action::HubEmergency,
        How::Keep => Action::HubKeep,
    };
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        authorize(p, action, &Target::none())?;
        let newest = b.newest_hub(B::view(unit))?;
        let n = match (&newest, how) {
            (None, How::First) => 1,
            (Some(_), How::First) => return Err(Error::Invalid("a page machine is on record; this is not the first".into())),
            (None, _) => return Err(Error::Invalid("no page machine is on record; the first is `first`".into())),
            (Some(h), _) => h.n.checked_add(1).ok_or_else(|| Error::Invalid("the page machine number is at its end".into()))?,
        };
        b.insert_hub(unit, &Hub { id: HubId::new(), n, machine: here.me.clone(), how })?;
        Ok(n)
    })
}

/// The newest `hub` row: who the page machine is, as this copy of the project stream says.
pub fn newest_hub<B: ProjectsStore>(b: &B, view: &B::View<'_>) -> Result<Option<Hub>, Fault> {
    b.newest_hub(view)
}

// --- to-dos (W18) ---

/// W18 `todo add`: the user or the project's manager. The intent it names, if one, is
/// resolved in this unit (`intent_project`: `work`'s read of the intent's project) and must
/// be of the same project.
pub fn add_todo<B: ProjectsStore>(
    b: &B,
    here: &Here<B>,
    caller: &Caller<'_, B>,
    project: &ProjectId,
    intent: Option<&IntentId>,
    text: &str,
    intent_project: impl Fn(&B::View<'_>, &IntentId) -> Result<Option<ProjectId>, Fault>,
) -> Result<TodoId, Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        found("project", project, b.project(B::view(unit), project)?)?;
        let row = authorize(p, Action::TodoWrite, &Target::project(project))?;
        require_serving(b, B::view(unit), here, row)?;
        nonempty("the to-do", text)?;
        if let Some(intent) = intent {
            let of = found("intent", intent, intent_project(B::view(unit), intent)?)?;
            if &of != project {
                return Err(Error::Invalid(format!("intent {intent} is of another project")));
            }
        }
        let todo = Todo { id: TodoId::new(), project: project.clone(), intent: intent.cloned(), text: text.to_string(), state: TodoState::Open };
        b.insert_todo(unit, &todo)?;
        Ok(todo.id)
    })
}

/// W18 `todo done`: the user or the project's manager. Done again changes nothing.
pub fn done_todo<B: ProjectsStore>(b: &B, here: &Here<B>, caller: &Caller<'_, B>, id: &TodoId) -> Result<(), Error> {
    b.write(&Side::Project, |unit| {
        let p = &caller.principal(B::view(unit))?;
        let mut todo = found("to-do", id, b.todo(B::view(unit), id)?)?;
        let row = authorize(p, Action::TodoWrite, &Target::project(&todo.project))?;
        require_serving(b, B::view(unit), here, row)?;
        if todo.state == TodoState::Open {
            todo.state = TodoState::Done;
            b.update_todo(unit, &todo)?;
        }
        Ok(())
    })
}

// --- reads (R1, R2, R2a, R3, R21) ---
//
// Each takes the caller's view, so that a read across owners (the brief) is one snapshot,
// and binds the caller in it.

/// What R1 and R2 return of a project: title, state, approvals, model settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectView {
    pub id: ProjectId,
    pub title: String,
    pub state: ProjectState,
    pub approvals: Approvals,
    pub manager: Model,
    pub lead: Model,
}

impl From<Project> for ProjectView {
    fn from(p: Project) -> ProjectView {
        ProjectView { id: p.id, title: p.title, state: p.state, approvals: p.approvals, manager: p.manager, lead: p.lead }
    }
}

/// R1, the projects of the sidebar: the open projects. The user only.
pub fn open_projects<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>) -> Result<Vec<ProjectView>, Error> {
    authorize(&caller.principal(view)?, Action::ReadSidebar, &Target::none())?;
    Ok(b.open_projects(view)?.into_iter().map(ProjectView::from).collect())
}

/// R2 a project: the user; its manager.
pub fn show_project<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, id: &ProjectId) -> Result<ProjectView, Error> {
    let p = caller.principal(view)?;
    let project = found("project", id, b.project(view, id)?)?;
    authorize(&p, Action::ReadProject, &Target::project(id))?;
    Ok(project.into())
}

/// R2a a project's repositories: the user; its manager; a teamlead or worker of an intent
/// of it.
pub fn repositories<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId) -> Result<Vec<Repository>, Error> {
    let p = caller.principal(view)?;
    found("project", project, b.project(view, project)?)?;
    authorize(&p, Action::ReadRepositories, &Target::project(project))?;
    Ok(b.repositories(view, project)?)
}

/// R3, its machines part: every registered machine (the harness rows are `agents`').
pub fn machines<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>) -> Result<Vec<Machine>, Error> {
    authorize(&caller.principal(view)?, Action::ReadMachines, &Target::none())?;
    Ok(b.machines(view)?)
}

/// R21 a project's to-dos, a page at a time in the order they were written: those after
/// `after` (from the first when none), at most `limit` (at most 500). The user; its manager.
pub fn todos<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId, after: Option<&TodoId>, limit: u32) -> Result<Vec<Todo>, Error> {
    const MOST: u32 = 500;
    let p = caller.principal(view)?;
    found("project", project, b.project(view, project)?)?;
    authorize(&p, Action::ReadTodos, &Target::project(project))?;
    if let Some(after) = after
        && found("to-do", after, b.todo(view, after)?)?.project != *project
    {
        return Err(Error::Invalid(format!("to-do {after} is of another project")));
    }
    Ok(b.todos(view, project, after, limit.clamp(1, MOST))?)
}

/// R21, the open to-dos of a project, all of them: what the manager's brief reads.
pub fn open_todos<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId) -> Result<Vec<Todo>, Error> {
    let p = caller.principal(view)?;
    found("project", project, b.project(view, project)?)?;
    authorize(&p, Action::ReadTodos, &Target::project(project))?;
    Ok(b.open_todos(view, project)?)
}

// --- reads for other modules, in their own unit or view ---

/// A project, for a module that has authorized its own row.
pub fn project<B: ProjectsStore>(b: &B, view: &B::View<'_>, id: &ProjectId) -> Result<Option<Project>, Fault> {
    b.project(view, id)
}

/// The open projects, for a module that has authorized its own row (`agents`' X12).
pub fn open_projects_here<B: ProjectsStore>(b: &B, view: &B::View<'_>) -> Result<Vec<Project>, Fault> {
    b.open_projects(view)
}

/// A repository, for a module that has authorized its own row (`line add` checks it is
/// active and, for a local path, on this machine).
pub fn repository<B: ProjectsStore>(b: &B, view: &B::View<'_>, id: &RepositoryId) -> Result<Option<Repository>, Fault> {
    b.repository(view, id)
}

/// A machine, for a module that has authorized its own row (`intent delegate` checks it is
/// registered and active).
pub fn machine<B: ProjectsStore>(b: &B, view: &B::View<'_>, id: &MachineId) -> Result<Option<Machine>, Fault> {
    b.machine(view, id)
}
