//! Every workspace's board. A workspace no project holds gets one of its
//! own, made with its first item: the project its repository or its name
//! already belongs to (on any connection), its folder added to that
//! project's roots; else a project named after it, rooted at its folder,
//! a subproject of the workspace whose folder holds it.

use super::*;
use crate::model::WorkPin;

/// How deep a workspace's outer workspaces are followed for its parent.
const OUTER_DEPTH: usize = 6;

/// What a checkout's repository is known by: its first commits and its
/// `origin`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Repository {
    roots: Vec<String>,
    origin: Option<String>,
}

/// A workspace as the board places it, with what its board is made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub place: WorkPlace,
    pub workspace_id: String,
    /// Its folder: its checkout, else its main pane's working directory.
    pub folder: Option<String>,
    /// A git checkout's repository: its main checkout.
    pub repository: Option<String>,
    /// The other workspaces of its connection, placed the same way.
    pub others: Vec<Placed>,
}

/// A workspace's board: the project it shows, as it is once the
/// workspace's first item is added.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaceBoard {
    pub project: WorkProject,
    /// The project is not made yet: its first item makes it.
    pub new: bool,
    /// What the first item writes: the projects made or given the
    /// workspace's folder, its outer workspaces' first.
    saves: Vec<WorkProject>,
}

/// A board's live items: those of its project and its subprojects not
/// done, and of them the For you ones (the Option-K switcher's counts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BoardCounts {
    pub open: usize,
    pub for_you: usize,
}

/// The counts of the board of project `id`.
pub fn board_counts(projects: &[WorkProject], items: &[WorkItem], id: &str) -> BoardCounts {
    let family = work_project_family(projects, id);
    let mut counts = BoardCounts::default();
    for item in items {
        if item.state == "done" || !family.contains(&item.project) {
            continue;
        }
        counts.open += 1;
        if item.state == "you" {
            counts.for_you += 1;
        }
    }
    counts
}

/// A live workspace with its board, as `work_list {boards: true}` lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceBoard {
    pub connection_id: String,
    pub workspace_id: String,
    pub label: String,
    pub folder: Option<String>,
    /// None: no folder, so no board.
    pub board: Option<PlaceBoard>,
    pub counts: BoardCounts,
}

/// Every live workspace's board, and the connections that did not answer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Boards {
    pub boards: Vec<WorkspaceBoard>,
    pub away: Vec<String>,
}

fn trimmed(path: &str) -> &str {
    if utf16_len(path) > 1 {
        path.trim_end_matches('/')
    } else {
        path
    }
}

fn holds(root: &str, path: &str) -> bool {
    let base = trimmed(root);
    !base.is_empty() && (path == base || path.starts_with(&format!("{base}/")))
}

/// Strictly inside `root`.
fn inside(root: &str, path: &str) -> bool {
    holds(root, path) && trimmed(path) != trimmed(root)
}

/// A project's id made of its name, as `work_project` makes it.
pub(crate) fn project_id_of(name: &str) -> String {
    static NOT_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9._-]+").expect("id"));
    let id = NOT_ID.replace_all(name, "-");
    let id = slice_utf16(id.trim_matches('-'), 64).to_owned();
    if id.is_empty() {
        "workspace".into()
    } else {
        id
    }
}

/// A remote's URL, the same however it is written: `git@host:a/b.git`,
/// `https://host/a/b`, `ssh://git@host/a/b/`.
fn same_origin(url: &str) -> String {
    let mut url = js_trim(url).to_lowercase();
    if let Some(at) = url.find("://") {
        url = url[at + 3..].to_owned();
    } else if let Some(colon) = url.find(':')
        && !url[..colon].contains('/')
    {
        url = format!("{}/{}", &url[..colon], &url[colon + 1..]);
    }
    if let Some(at) = url.find('@')
        && !url[..at].contains('/')
    {
        url = url[at + 1..].to_owned();
    }
    let url = url.trim_end_matches('/');
    url.strip_suffix(".git").unwrap_or(url).to_owned()
}

/// A workspace as the board places it, from its connection's lists.
fn placed_from(connection_id: &str, workspace: &Workspace, panes: &[Pane]) -> Option<Placed> {
    let label = workspace.label.clone().filter(|label| !label.is_empty())?;
    let own: Vec<&Pane> = panes
        .iter()
        .filter(|pane| pane.workspace_id.as_deref() == Some(workspace.workspace_id.as_str()))
        .collect();
    let nonempty = |path: Option<&String>| path.filter(|path| !path.is_empty()).cloned();
    let tree = workspace.worktree.clone().unwrap_or_default();
    let checkout =
        nonempty(tree.checkout_path.as_ref()).or_else(|| nonempty(workspace.cwd.as_ref()));
    let repository = nonempty(tree.repo_root.as_ref());
    let main = own.first().and_then(|pane| {
        nonempty(pane.cwd.as_ref()).or_else(|| nonempty(pane.foreground_cwd.as_ref()))
    });
    let mut paths: Vec<String> = Vec::new();
    if let Some(checkout) = &checkout {
        for path in [Some(checkout), repository.as_ref()].into_iter().flatten() {
            if !paths.contains(path) {
                paths.push(path.clone());
            }
        }
    } else if let Some(main) = &main {
        paths.push(main.clone());
    }
    Some(Placed {
        place: WorkPlace {
            connection_id: connection_id.to_owned(),
            workspace_id: workspace.workspace_id.clone(),
            label,
            paths,
            pane_ids: own.iter().map(|pane| pane.pane_id.clone()).collect(),
        },
        workspace_id: workspace.workspace_id.clone(),
        folder: checkout.or(main),
        repository: tree.checkout_path.is_some().then_some(repository).flatten(),
        others: Vec::new(),
    })
}

impl WorkService {
    /// A workspace as the board places it (by its id, or one of its
    /// panes'), with the other workspaces of its connection; None when
    /// its connection does not answer in time or does not know it.
    pub async fn placed_of(
        &self,
        connection_id: &str,
        workspace_id: Option<&str>,
        pane_id: Option<&str>,
    ) -> Option<Placed> {
        let (panes, mut all) = self.placed_on(connection_id).await?;
        let workspace_id = workspace_id.map(str::to_owned).or_else(|| {
            panes
                .iter()
                .find(|pane| Some(pane.pane_id.as_str()) == pane_id)
                .and_then(|pane| pane.workspace_id.clone())
        })?;
        let at = all
            .iter()
            .position(|each| each.workspace_id == workspace_id)?;
        let mut placed = all.remove(at);
        placed.others = all;
        Some(placed)
    }

    /// Every workspace of a connection as the board places it (their
    /// `others` empty), with its panes; None when the connection does not
    /// answer in time.
    async fn placed_on(&self, connection_id: &str) -> Option<(Vec<Pane>, Vec<Placed>)> {
        let deps = self.deps();
        if !deps.has_places() {
            return None;
        }
        let read = async {
            let (panes, workspaces) =
                tokio::join!(deps.panes(connection_id), deps.workspaces(connection_id));
            Some((panes.ok()?, workspaces.ok()?))
        };
        let late = self.inner.clock.sleep(Duration::from_millis(WORK_PLACE_MS));
        let (panes, workspaces) = tokio::select! {
            listed = read => listed?,
            () = late => return None,
        };
        let all = workspaces
            .iter()
            .filter_map(|workspace| placed_from(connection_id, workspace, &panes))
            .collect();
        Some((panes, all))
    }

    /// A workspace to pin to a project: its id and label on its
    /// connection, which must know it now.
    pub(super) async fn workspace_pin(
        &self,
        connection_id: &str,
        workspace_id: &str,
    ) -> WorkResult<WorkPin> {
        let Some((_, placed)) = self.placed_on(connection_id).await else {
            return Err(WorkError::with(
                format!("{connection_id} does not answer: pin the workspace once it is connected"),
                "unavailable",
            ));
        };
        let Some(found) = placed.iter().find(|each| each.workspace_id == workspace_id) else {
            return Err(WorkError::not_found(format!(
                "no workspace {workspace_id} on {connection_id}"
            )));
        };
        Ok(WorkPin {
            connection_id: connection_id.to_owned(),
            workspace_id: workspace_id.to_owned(),
            label: found.place.label.clone(),
        })
    }

    /// `work_list {boards: true}`: every live workspace of every connection
    /// with its board (`bridge.work.place`'s), in their connections' order;
    /// the connections that did not answer in time are `away`.
    pub async fn boards(&self) -> WorkResult<Boards> {
        self.seed().await?;
        let mut out = Boards::default();
        if !self.deps().has_places() {
            return Ok(out);
        }
        let connections = self.deps().connection_ids().await;
        let listed = futures_util::future::join_all(
            connections
                .iter()
                .map(|connection_id| self.placed_on(connection_id)),
        )
        .await;
        let mut placed = Vec::new();
        for (connection_id, listed) in connections.iter().zip(listed) {
            let Some((_, all)) = listed else {
                out.away.push(connection_id.clone());
                continue;
            };
            for (at, workspace) in all.iter().enumerate() {
                let mut workspace = workspace.clone();
                workspace.others = all
                    .iter()
                    .enumerate()
                    .filter(|(other, _)| *other != at)
                    .map(|(_, each)| each.clone())
                    .collect();
                placed.push(workspace);
            }
        }
        let meta = WorkMeta::user();
        let boards = futures_util::future::join_all(
            placed.iter().map(|placed| self.place_board(placed, &meta)),
        )
        .await;
        let (projects, items) =
            self.read(|store| (store.projects().to_vec(), store.items().to_vec()));
        out.boards = placed
            .into_iter()
            .zip(boards)
            .map(|(placed, board)| WorkspaceBoard {
                connection_id: placed.place.connection_id,
                workspace_id: placed.workspace_id,
                label: placed.place.label,
                folder: placed.folder,
                counts: board
                    .as_ref()
                    .map(|board| board_counts(&projects, &items, &board.project.id))
                    .unwrap_or_default(),
                board,
            })
            .collect();
        Ok(out)
    }

    /// A checkout's repository, asked of git once.
    async fn repository_of(&self, connection_id: &str, path: &str) -> Option<Repository> {
        let key = format!("{connection_id}\n{path}");
        if let Some(known) = self
            .inner
            .repositories
            .lock()
            .expect("repositories")
            .get(&key)
        {
            return known.clone();
        }
        let deps = self.deps();
        let args = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
        let (roots, origin) = tokio::join!(
            deps.git(
                path,
                args(&["rev-list", "--max-parents=0", "HEAD"]),
                Some(connection_id)
            ),
            deps.git(
                path,
                args(&["config", "--get", "remote.origin.url"]),
                Some(connection_id)
            ),
        );
        // Not run (the connection is away): asked again next time.
        roots.code?;
        let found = (roots.code == Some(0)).then(|| {
            let mut roots: Vec<String> = unix_lines(&roots.stdout)
                .lines()
                .map(|line| js_trim(line).to_owned())
                .filter(|line| !line.is_empty())
                .collect();
            roots.sort();
            Repository {
                roots,
                origin: (origin.code == Some(0))
                    .then(|| same_origin(&origin.stdout))
                    .filter(|origin| !origin.is_empty()),
            }
        });
        self.inner
            .repositories
            .lock()
            .expect("repositories")
            .insert(key, found.clone());
        found
    }

    /// A checkout's repository, given up on after `WORK_PLACE_MS`.
    async fn repository_within(&self, connection_id: &str, path: &str) -> Option<Repository> {
        let late = self.inner.clock.sleep(Duration::from_millis(WORK_PLACE_MS));
        tokio::select! {
            found = self.repository_of(connection_id, path) => found,
            () = late => None,
        }
    }

    /// The project one of whose roots is a checkout of the same
    /// repository (the same `origin` first, else the same first commit).
    async fn same_repository(
        &self,
        connection_id: &str,
        checkout: &str,
        projects: &[WorkProject],
    ) -> Option<String> {
        if !self.deps().has_git() {
            return None;
        }
        // Each checkout asked at once, a connection away given up on alone.
        let mine = self.repository_within(connection_id, checkout).await?;
        let roots: Vec<(&WorkProject, &WorkRoot)> = projects
            .iter()
            .flat_map(|project| project.roots.iter().map(move |root| (project, root)))
            .filter(|(_, root)| {
                !(root.connection_id == connection_id && trimmed(&root.path) == trimmed(checkout))
            })
            .collect();
        let theirs = futures_util::future::join_all(
            roots
                .iter()
                .map(|(_, root)| self.repository_within(&root.connection_id, &root.path)),
        )
        .await;
        let found = |same: &dyn Fn(&Repository) -> bool| {
            roots
                .iter()
                .zip(&theirs)
                .find(|(_, theirs)| theirs.as_ref().is_some_and(same))
                .map(|((project, _), _)| project.id.clone())
        };
        found(&|theirs| mine.origin.is_some() && theirs.origin == mine.origin)
            .or_else(|| found(&|theirs| theirs.roots.iter().any(|sha| mine.roots.contains(sha))))
    }

    /// The agent session running in a workspace: the adding agent's when
    /// it is there, else the first of its panes'.
    async fn workspace_session(&self, placed: &Placed, meta: &WorkMeta) -> Option<String> {
        let ours = |address: &str| {
            parse_agent_address(address).is_some_and(|parsed| {
                parsed.connection_id == placed.place.connection_id
                    && placed.place.pane_ids.contains(&parsed.pane_id)
            })
        };
        if meta.is_agent()
            && let Some(address) = meta.address.as_deref()
            && ours(address)
        {
            return Some(address.to_owned());
        }
        let sessions = self.deps().sessions()?.await.ok()?;
        placed.place.pane_ids.iter().find_map(|pane| {
            sessions
                .iter()
                .find(|address| {
                    ours(address)
                        && parse_agent_address(address)
                            .is_some_and(|parsed| &parsed.pane_id == pane)
                })
                .cloned()
        })
    }

    /// When a workspace's own project's items are done: reachable from
    /// its repository's upstream branch (or the branch its main checkout
    /// is on).
    async fn workspace_done_rule(&self, placed: &Placed, folder: &str) -> WorkDoneRule {
        let connection_id = placed.place.connection_id.clone();
        let Some(repository) = placed.repository.clone() else {
            return WorkDoneRule::Branch {
                root: folder.to_owned(),
                branch: "main".into(),
                connection_id: Some(connection_id),
            };
        };
        let deps = self.deps();
        let mut branch = None;
        if deps.has_git() {
            for args in [
                ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
                ["rev-parse", "--abbrev-ref", "HEAD"],
            ] {
                let read = deps
                    .git(
                        &repository,
                        args.iter().map(|word| (*word).to_owned()).collect(),
                        Some(&connection_id),
                    )
                    .await;
                let name = js_trim(&read.stdout).to_owned();
                if read.code == Some(0) && !name.is_empty() && name != "HEAD" {
                    branch = Some(name);
                    break;
                }
            }
        }
        WorkDoneRule::Branch {
            root: repository,
            branch: branch.unwrap_or_else(|| "main".into()),
            connection_id: Some(connection_id),
        }
    }

    /// A workspace's board: the project holding it, else the one its
    /// repository or name belongs to (its folder joining its roots), else
    /// its own, to be made, a subproject of its outer workspace's.
    pub async fn place_board(&self, placed: &Placed, meta: &WorkMeta) -> Option<PlaceBoard> {
        self.board_at(placed, meta, 0).await
    }

    fn board_at<'a>(
        &'a self,
        placed: &'a Placed,
        meta: &'a WorkMeta,
        depth: usize,
    ) -> BoxFuture<'a, Option<PlaceBoard>> {
        Box::pin(async move {
            let projects = self.read(|store| store.projects().to_vec());
            if let Some((project, _, _)) = work_place_scope(&placed.place, &projects) {
                return Some(PlaceBoard {
                    project: project.clone(),
                    new: false,
                    saves: Vec::new(),
                });
            }
            let folder = trimmed(placed.folder.as_deref()?).to_owned();
            let connection_id = &placed.place.connection_id;
            let root = WorkRoot {
                connection_id: connection_id.clone(),
                path: folder.clone(),
                auto: true,
            };
            let join = |project: &WorkProject| {
                let mut project = project.clone();
                let has = project.roots.iter().any(|each| {
                    &each.connection_id == connection_id && trimmed(&each.path) == folder
                });
                if !has {
                    project.roots.push(root.clone());
                }
                PlaceBoard {
                    saves: if has {
                        Vec::new()
                    } else {
                        vec![project.clone()]
                    },
                    project,
                    new: false,
                }
            };
            if let Some(repository) = &placed.repository
                && let Some(id) = self
                    .same_repository(connection_id, repository, &projects)
                    .await
                && let Some(project) = projects.iter().find(|each| each.id == id)
            {
                return Some(join(project));
            }
            let name = one_line(&placed.place.label, 80).to_lowercase();
            let id = project_id_of(&name);
            if let Some(project) = projects
                .iter()
                .find(|each| each.name == name || each.id == id)
            {
                return Some(join(project));
            }
            let mut saves = Vec::new();
            // Inside a workspace's own root: that project's subproject.
            let mut parent = projects
                .iter()
                .flat_map(|project| project.roots.iter().map(move |root| (project, root)))
                .filter(|(_, each)| {
                    each.auto && &each.connection_id == connection_id && inside(&each.path, &folder)
                })
                .max_by_key(|(_, each)| utf16_len(&each.path))
                .map(|(project, _)| project.id.clone());
            // Else inside another workspace's folder: its board's.
            if parent.is_none() && depth < OUTER_DEPTH {
                let outer = placed
                    .others
                    .iter()
                    .filter(|other| {
                        other
                            .folder
                            .as_deref()
                            .is_some_and(|theirs| inside(theirs, &folder))
                    })
                    .max_by_key(|other| other.folder.as_deref().map_or(0, utf16_len));
                if let Some(outer) = outer {
                    let outer = Placed {
                        others: placed
                            .others
                            .iter()
                            .filter(|other| other.workspace_id != outer.workspace_id)
                            .cloned()
                            .collect(),
                        ..outer.clone()
                    };
                    if let Some(board) = self.board_at(&outer, meta, depth + 1).await
                        && board.project.id != id
                    {
                        parent = Some(board.project.id.clone());
                        saves.extend(board.saves);
                    }
                }
            }
            let done = self.workspace_done_rule(placed, &folder).await;
            let coordinator = if depth == 0 {
                self.workspace_session(placed, meta).await
            } else {
                self.workspace_session(placed, &WorkMeta::user()).await
            };
            let project = WorkProject {
                id,
                name,
                roots: vec![root],
                done,
                tags: None,
                coordinator: coordinator.map(|session| WorkCoordinator { session }),
                parent,
                workspaces: Vec::new(),
            };
            saves.push(project.clone());
            Some(PlaceBoard {
                project,
                new: true,
                saves,
            })
        })
    }

    /// Writes what a workspace's first item makes: its projects, and the
    /// projects of the workspaces inside a new one's folder become its
    /// subprojects.
    async fn make_board(&self, board: &PlaceBoard, meta: &WorkMeta) -> WorkResult<()> {
        if board.saves.is_empty() {
            return Ok(());
        }
        for project in &board.saves {
            let made = self.read(|store| store.project(&project.id).is_none());
            self.write(|store| store.save_project(project.clone()))?;
            if !made {
                continue;
            }
            let Some(root) = project.roots.iter().find(|root| root.auto) else {
                continue;
            };
            let inner: Vec<WorkProject> = self.read(|store| {
                store
                    .projects()
                    .iter()
                    .filter(|each| {
                        each.id != project.id
                            && each.parent.is_none()
                            && each.roots.iter().any(|theirs| {
                                theirs.auto
                                    && theirs.connection_id == root.connection_id
                                    && inside(&root.path, &theirs.path)
                            })
                    })
                    .cloned()
                    .collect()
            });
            for mut each in inner {
                each.parent = Some(project.id.clone());
                self.write(|store| store.save_project(each))?;
            }
        }
        self.push(WorkPush {
            changed: vec!["projects"],
            item: None,
            by: meta.by,
            summary: meta.is_agent().then(|| {
                summary_of(
                    meta,
                    &format!(
                        "{} project {}",
                        if board.new { "made" } else { "joined" },
                        board.project.name
                    ),
                )
            }),
        });
        Ok(())
    }

    /// The project an item is added to: the one named, else the board of
    /// the workspace it is added from (the project whose root holds it,
    /// the closest, else the one its repository or name belongs to, else
    /// its own, made with this first item), whatever connection it is on.
    /// An agent whose workspace cannot be told names the project or is
    /// refused; the user's own add with none goes to roamgate. A workspace
    /// with no project yet also makes its own when the add names it (its
    /// name), from that workspace.
    pub(super) async fn project_for_add(
        &self,
        requested: Option<&str>,
        from: Option<&Placed>,
        meta: &WorkMeta,
    ) -> WorkResult<WorkProject> {
        let wanted = requested.map(js_trim).filter(|named| !named.is_empty());
        if wanted.is_none() {
            return self.workspace_project(from, meta).await;
        }
        let named = self.project_of(requested);
        let Some(from) = from else {
            return named;
        };
        let fits = |board: &PlaceBoard| match (&named, wanted) {
            (Ok(project), _) => board.project.id == project.id,
            (Err(_), Some(wanted)) => {
                board.project.id == wanted || board.project.name == wanted.to_lowercase()
            }
            (Err(_), None) => false,
        };
        if named.as_ref().is_ok_and(|project| {
            work_place_scope(&from.place, std::slice::from_ref(project)).is_some()
        }) {
            return named;
        }
        match self.place_board(from, meta).await {
            Some(board) if fits(&board) => {
                self.make_board(&board, meta).await?;
                Ok(self
                    .read(|store| store.project(&board.project.id).cloned())
                    .unwrap_or(board.project))
            }
            _ => named,
        }
    }

    /// The project of an add that names none: its workspace's board, made
    /// when new.
    async fn workspace_project(
        &self,
        from: Option<&Placed>,
        meta: &WorkMeta,
    ) -> WorkResult<WorkProject> {
        let Some(from) = from else {
            if !meta.is_agent() {
                return self.project_of(None);
            }
            return Err(WorkError::invalid(match meta.address.as_deref() {
                Some(address) => format!(
                    "project is required: the workspace of {} could not be told (its connection did not answer, or does not know that pane); name the project (work_list lists them), or the new one to make",
                    slice_utf16(address, 80)
                ),
                None => "project is required: this call names no agent session, so its workspace is unknown; name the project (work_list lists them), or the new one to make".to_owned(),
            }));
        };
        let Some(board) = self.place_board(from, meta).await else {
            return Err(WorkError::invalid(format!(
                "project is required: workspace \"{}\" has no folder to make its project at; name the project (work_list lists them)",
                one_line(&from.place.label, 60)
            )));
        };
        self.make_board(&board, meta).await?;
        Ok(self
            .read(|store| store.project(&board.project.id).cloned())
            .unwrap_or(board.project))
    }

    /// `bridge.work.place`: the board of a workspace (by its id, or a
    /// pane's), as its first item will make it when it has none yet.
    pub async fn place(&self, params: &Params) -> WorkResult<Option<PlaceBoard>> {
        self.seed().await?;
        let connection_id = str_param(params, "connectionId")
            .filter(|id| !id.is_empty())
            .ok_or_else(|| WorkError::invalid("connectionId is required"))?;
        let workspace_id = str_param(params, "workspaceId").filter(|id| !id.is_empty());
        let pane_id = str_param(params, "paneId").filter(|id| !id.is_empty());
        if workspace_id.is_none() && pane_id.is_none() {
            return Err(WorkError::invalid("workspaceId or paneId is required"));
        }
        let Some(placed) = self.placed_of(connection_id, workspace_id, pane_id).await else {
            return Ok(None);
        };
        Ok(self.place_board(&placed, &WorkMeta::user()).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_compare_however_written() {
        let one = same_origin("git@github.com:owner/roamgate.git");
        assert_eq!(one, "github.com/owner/roamgate");
        assert_eq!(same_origin("https://github.com/owner/roamgate/"), one);
        assert_eq!(same_origin("ssh://git@github.com/owner/roamgate"), one);
        assert_ne!(same_origin("/srv/git/roamgate"), one);
    }

    #[test]
    fn ids_of_workspace_names() {
        assert_eq!(project_id_of("reviews / roamgate"), "reviews-roamgate");
        assert_eq!(
            project_id_of("clauth and claude proxy"),
            "clauth-and-claude-proxy"
        );
        assert_eq!(project_id_of("!!"), "workspace");
    }
}
