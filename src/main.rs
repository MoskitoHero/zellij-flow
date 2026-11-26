use serde::Deserialize;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use zellij_tile::prelude::actions::{Action, RunCommandAction};
use zellij_tile::prelude::*;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Focus {
    tab: String,
    pane: Option<String>,
    #[serde(default, rename = "new")]
    new_pane: bool,
    #[serde(default)]
    hold: bool,
    command: Vec<String>,
}

impl Focus {
    fn parse(payload: &str) -> Result<Self, String> {
        let focus: Self = serde_json::from_str(payload).map_err(|error| error.to_string())?;
        if focus.tab.is_empty()
            || focus.pane.as_ref().is_some_and(String::is_empty)
            || focus.command.first().is_none_or(String::is_empty)
            || focus
                .tab
                .chars()
                .chain(focus.pane.iter().flat_map(|name| name.chars()))
                .any(char::is_control)
            || focus.command.iter().any(|arg| arg.contains('\0'))
        {
            return Err("tab, pane and command must be valid non-empty names".into());
        }
        Ok(focus)
    }

    fn pane_name(&self) -> &str {
        self.pane.as_deref().unwrap_or(&self.tab)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Decision {
    CreateTab,
    GoToTab,
    FocusPane(u32),
    StackPane(u32),
    NoStackTarget,
}

// Zellij appends an exit marker to the name of a tab whose only visible pane has exited.
fn tab_is_named(tab: &TabInfo, name: &str) -> bool {
    let reported = tab.name.as_str();
    reported == name
        || reported
            .strip_suffix(" [ EXITED ] ")
            .is_some_and(|base| base == name)
        || reported
            .strip_suffix(" ] ")
            .and_then(|rest| rest.rsplit_once(" [ EXIT CODE: "))
            .is_some_and(|(base, _)| base == name)
}

fn decide(focus: &Focus, tabs: &[TabInfo], manifest: &PaneManifest) -> Decision {
    let Some(tab) = tabs.iter().find(|tab| tab_is_named(tab, &focus.tab)) else {
        return Decision::CreateTab;
    };
    let panes = manifest
        .panes
        .get(&tab.position)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if !focus.new_pane {
        let Some(name) = &focus.pane else {
            return Decision::GoToTab;
        };
        if let Some(pane) = panes
            .iter()
            .find(|pane| !pane.is_plugin && !pane.is_floating && pane.title == *name)
        {
            return Decision::FocusPane(pane.id);
        }
    }
    panes
        .iter()
        .filter(|pane| !pane.is_plugin && !pane.is_floating && !pane.is_suppressed)
        .find(|pane| pane.is_focused)
        .or_else(|| {
            panes
                .iter()
                .find(|pane| !pane.is_plugin && !pane.is_floating && !pane.is_suppressed)
        })
        .map_or(Decision::NoStackTarget, |pane| Decision::StackPane(pane.id))
}

struct InFlight {
    id: u64,
    tab: String,
    existing_panes: Option<HashSet<u32>>,
    started: Instant,
}

#[derive(Default)]
struct State {
    ready: bool,
    denied: bool,
    tabs: Option<Vec<TabInfo>>,
    panes: Option<PaneManifest>,
    pending: VecDeque<Result<(Focus, Option<PathBuf>), String>>,
    in_flight: Option<InFlight>,
    next_id: u64,
}

register_plugin!(State);

impl ZellijPlugin for State {
    fn load(&mut self, _: BTreeMap<String, String>) {
        request_permission(&[
            PermissionType::ReadApplicationState,
            PermissionType::ChangeApplicationState,
            PermissionType::RunCommands,
            PermissionType::RunActionsAsUser,
        ]);
        subscribe(&[
            EventType::PermissionRequestResult,
            EventType::TabUpdate,
            EventType::PaneUpdate,
            EventType::Timer,
            EventType::ActionComplete,
        ]);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::PermissionRequestResult(PermissionStatus::Granted) => self.ready = true,
            Event::PermissionRequestResult(PermissionStatus::Denied) => {
                self.denied = true;
                self.pending.clear();
                eprintln!("flow: permissions denied");
            }
            Event::TabUpdate(tabs) => self.tabs = Some(tabs),
            Event::PaneUpdate(panes) => self.panes = Some(panes),
            Event::Timer(_) => self.check_timeout(),
            Event::ActionComplete(Action::NewBlockingPane { .. }, pane_id, context) => {
                if self.in_flight.as_ref().is_some_and(|flight| {
                    context.get("flow-creation") == Some(&flight.id.to_string())
                }) {
                    self.in_flight = None;
                    if pane_id.is_none() {
                        self.show_error("pane creation failed");
                    }
                }
            }
            _ => {}
        }
        self.drain();
        false
    }

    fn pipe(&mut self, message: PipeMessage) -> bool {
        if message.name == "focus" {
            if self.denied {
                eprintln!("flow: permissions denied");
            } else {
                self.pending.push_back(
                    message
                        .payload
                        .as_deref()
                        .ok_or_else(|| "missing payload".into())
                        .and_then(Focus::parse)
                        .map(|focus| {
                            (
                                focus,
                                if self.ready && self.panes.is_some() {
                                    current_cwd()
                                } else {
                                    None
                                },
                            )
                        }),
                );
                self.drain();
            }
        }
        false
    }
}

impl State {
    fn pane_ids(&self, tab_name: &str) -> Option<HashSet<u32>> {
        let tab = self
            .tabs
            .as_ref()?
            .iter()
            .find(|tab| tab_is_named(tab, tab_name))?;
        Some(
            self.panes
                .as_ref()?
                .panes
                .get(&tab.position)?
                .iter()
                .filter(|pane| !pane.is_plugin)
                .map(|pane| pane.id)
                .collect(),
        )
    }

    fn creation_observed(&self) -> bool {
        let Some(in_flight) = &self.in_flight else {
            return true;
        };
        let Some(current) = self.pane_ids(&in_flight.tab) else {
            return false;
        };
        match &in_flight.existing_panes {
            None => !current.is_empty(),
            Some(previous) => current.iter().any(|id| !previous.contains(id)),
        }
    }

    fn created_pane(&self) -> Option<u32> {
        let in_flight = self.in_flight.as_ref()?;
        let previous = in_flight.existing_panes.as_ref()?;
        let current = self.pane_ids(&in_flight.tab)?;
        current.into_iter().find(|id| !previous.contains(id))
    }

    fn check_timeout(&mut self) {
        let Some(in_flight) = &self.in_flight else {
            return;
        };
        let remaining = Duration::from_secs(2).saturating_sub(in_flight.started.elapsed());
        if remaining.is_zero() {
            self.in_flight = None;
            self.show_error("pane creation did not complete");
        } else {
            set_timeout(remaining.as_secs_f64());
        }
    }

    fn drain(&mut self) {
        if !self.ready || self.tabs.is_none() || self.panes.is_none() {
            return;
        }
        if !self.creation_observed() {
            return;
        }
        if let Some(id) = self.created_pane() {
            // Zellij does not focus panes created under an explicit target.
            focus_terminal_pane(id, false, false);
        }
        self.in_flight = None;
        while let Some(request) = self.pending.pop_front() {
            match request {
                Ok((focus, cwd)) => self.apply(focus, cwd),
                Err(error) => self.show_error(&error),
            }
            if self.in_flight.is_some() {
                break;
            }
        }
    }

    fn apply(&mut self, focus: Focus, cwd: Option<PathBuf>) {
        let decision = decide(
            &focus,
            self.tabs.as_ref().unwrap(),
            self.panes.as_ref().unwrap(),
        );
        match decision {
            Decision::CreateTab => {
                let action = match new_tab_action(&focus, cwd.or_else(current_cwd)) {
                    Ok(action) => action,
                    Err(error) => {
                        self.show_error(&format!("invalid tab layout: {error}"));
                        return;
                    }
                };
                let context = self.wait_for_creation(focus.tab, None);
                // Run asynchronously: the plugin thread must be free to load the compact bar.
                run_action(action, context);
            }
            Decision::GoToTab => go_to_tab_name(&focus.tab),
            Decision::FocusPane(id) => focus_terminal_pane(id, false, false),
            Decision::StackPane(id) => {
                let previous = self.pane_ids(&focus.tab).unwrap_or_default();
                let cwd = cwd.or_else(current_cwd);
                go_to_tab_name(&focus.tab);
                let command = RunCommandAction {
                    command: focus.command[0].clone().into(),
                    args: focus.command[1..].to_vec(),
                    cwd,
                    hold_on_close: focus.hold,
                    ..Default::default()
                };
                let pane_name = focus.pane_name().to_owned();
                let context = self.wait_for_creation(focus.tab, Some(previous));
                // NewStackedPane loses its command and name in the 0.46 plugin protocol.
                run_action(
                    Action::NewBlockingPane {
                        placement: NewPanePlacement::Stacked {
                            pane_id_to_stack_under: Some(PaneId::Terminal(id)),
                            borderless: None,
                            border_style: None,
                        },
                        pane_name: Some(pane_name),
                        command: Some(command),
                        unblock_condition: None,
                        near_current_pane: true,
                        no_focus: false,
                        tab_id: None,
                    },
                    context,
                );
            }
            Decision::NoStackTarget => {
                self.show_error("tab has no tiled terminal pane to stack under")
            }
        }
    }

    fn wait_for_creation(
        &mut self,
        tab: String,
        existing_panes: Option<HashSet<u32>>,
    ) -> BTreeMap<String, String> {
        self.next_id += 1;
        self.in_flight = Some(InFlight {
            id: self.next_id,
            tab,
            existing_panes,
            started: Instant::now(),
        });
        set_timeout(2.0);
        BTreeMap::from([("flow-creation".into(), self.next_id.to_string())])
    }

    fn show_error(&self, error: &str) {
        eprintln!("flow: {error}");
        let command = CommandToRun::new_with_args(
            "/bin/sh",
            vec![
                "-c",
                "printf 'flow: %s\\nPress Enter to finish.\\n' \"$1\"; read -r _",
                "flow-error",
                error,
            ],
        );
        open_command_pane(command, BTreeMap::new());
    }
}

fn pane_layout() -> serde_json::Value {
    serde_json::json!({
        "children_split_direction": "Vertical",
        "children": [],
        "children_are_stacked": false,
        "is_expanded_in_stack": false,
        "run_instructions_to_ignore": [],
        "hide_floating_panes": false
    })
}

fn current_cwd() -> Option<PathBuf> {
    get_focused_pane_info()
        .and_then(|(_, pane)| get_pane_cwd(pane))
        .ok()
}

fn new_tab_action(focus: &Focus, cwd: Option<PathBuf>) -> Result<Action, serde_json::Error> {
    // zellij-tile exposes Action but not its layout types, so deserialize its 0.46 layout shape.
    let mut pane = pane_layout();
    pane["name"] = focus.pane_name().into();
    pane["focus"] = true.into();
    pane["run"] = serde_json::json!({"command": {
        "command": focus.command[0],
        "args": focus.command[1..],
        "hold_on_close": focus.hold,
        "cwd": cwd
    }});
    let mut bar = pane_layout();
    bar["split_size"] = serde_json::json!({"Fixed": 1});
    bar["borderless"] = true.into();
    bar["run"] = serde_json::json!({"plugin": {"Alias": {"name": "compact-bar"}}});
    let mut layout = pane_layout();
    // Horizontal stacks the children top to bottom; Vertical would put the 1-cell bar beside the pane.
    layout["children_split_direction"] = "Horizontal".into();
    layout["children"] = serde_json::json!([pane, bar]);
    Ok(Action::NewTab {
        tiled_layout: Some(serde_json::from_value(layout)?),
        floating_layouts: vec![],
        swap_tiled_layouts: None,
        swap_floating_layouts: None,
        tab_name: Some(focus.tab.clone()),
        should_change_focus_to_new_tab: true,
        cwd,
        initial_panes: None,
        first_pane_unblock_condition: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn focus(pane: Option<&str>, new_pane: bool) -> Focus {
        Focus {
            tab: "AI".into(),
            pane: pane.map(str::to_owned),
            new_pane,
            hold: false,
            command: vec!["nu".into()],
        }
    }

    fn fixture() -> (Vec<TabInfo>, PaneManifest) {
        let tabs = vec![TabInfo {
            name: "AI".into(),
            position: 0,
            ..Default::default()
        }];
        let panes = vec![
            PaneInfo {
                id: 1,
                title: "claude".into(),
                is_focused: true,
                ..Default::default()
            },
            PaneInfo {
                id: 2,
                title: "opencode".into(),
                ..Default::default()
            },
            PaneInfo {
                id: 3,
                title: "omp".into(),
                is_plugin: true,
                ..Default::default()
            },
            PaneInfo {
                id: 4,
                title: "float".into(),
                is_floating: true,
                ..Default::default()
            },
            PaneInfo {
                id: 5,
                title: "hidden".into(),
                is_suppressed: true,
                ..Default::default()
            },
        ];
        (
            tabs,
            PaneManifest {
                panes: HashMap::from([(0, panes)]),
            },
        )
    }

    #[test]
    fn chooses_create_focus_stack_or_tab() {
        let (tabs, panes) = fixture();
        assert_eq!(
            decide(&focus(Some("claude"), false), &[], &panes),
            Decision::CreateTab
        );
        assert_eq!(
            decide(&focus(Some("claude"), false), &tabs, &panes),
            Decision::FocusPane(1)
        );
        assert_eq!(
            decide(&focus(Some("opencode"), false), &tabs, &panes),
            Decision::FocusPane(2)
        );
        assert_eq!(
            decide(&focus(Some("omp"), false), &tabs, &panes),
            Decision::StackPane(1)
        );
        assert_eq!(
            decide(&focus(Some("float"), false), &tabs, &panes),
            Decision::StackPane(1)
        );
        // Hidden members of a stack list are suppressed but still ours to focus.
        assert_eq!(
            decide(&focus(Some("hidden"), false), &tabs, &panes),
            Decision::FocusPane(5)
        );
        assert_eq!(
            decide(&focus(Some("claude"), true), &tabs, &panes),
            Decision::StackPane(1)
        );
        assert_eq!(
            decide(&focus(None, false), &tabs, &panes),
            Decision::GoToTab
        );
        assert_eq!(
            decide(&focus(None, true), &tabs, &panes),
            Decision::StackPane(1)
        );
    }

    #[test]
    fn finds_a_tab_whose_name_carries_an_exit_marker() {
        let (mut tabs, panes) = fixture();
        for name in ["AI [ EXITED ] ", "AI [ EXIT CODE: 2 ] "] {
            tabs[0].name = name.into();
            assert_eq!(
                decide(&focus(Some("opencode"), false), &tabs, &panes),
                Decision::FocusPane(2)
            );
        }
        tabs[0].name = "AI2 [ EXITED ] ".into();
        assert_eq!(
            decide(&focus(Some("opencode"), false), &tabs, &panes),
            Decision::CreateTab
        );
    }

    #[test]
    fn queues_messages_until_the_first_pane_update() {
        let mut state = State {
            ready: true,
            tabs: Some(vec![]),
            ..Default::default()
        };
        state.pipe(PipeMessage {
            source: PipeSource::Keybind,
            name: "focus".into(),
            payload: Some(r#"{"tab":"AI","command":["nu"]}"#.into()),
            args: BTreeMap::new(),
            is_private: true,
        });
        assert_eq!(state.pending.len(), 1);
        assert!(state.in_flight.is_none());
    }

    #[test]
    fn only_matching_completed_stack_releases_a_pending_creation() {
        let mut state = State {
            in_flight: Some(InFlight {
                id: 2,
                tab: "AI".into(),
                existing_panes: Some(HashSet::new()),
                started: Instant::now(),
            }),
            ..Default::default()
        };
        let action = Action::NewBlockingPane {
            placement: NewPanePlacement::default(),
            pane_name: None,
            command: None,
            unblock_condition: None,
            near_current_pane: false,
            no_focus: false,
            tab_id: None,
        };
        state.update(Event::ActionComplete(
            action.clone(),
            Some(PaneId::Terminal(9)),
            BTreeMap::from([("flow-creation".into(), "1".into())]),
        ));
        assert!(state.in_flight.is_some());
        state.update(Event::ActionComplete(
            action,
            Some(PaneId::Terminal(9)),
            BTreeMap::from([("flow-creation".into(), "2".into())]),
        ));
        assert!(state.in_flight.is_none());
    }

    #[test]
    fn rejects_bad_payloads_and_preserves_layout_values() {
        assert!(Focus::parse("{").is_err());
        assert!(Focus::parse(r#"{"tab":"AI","command":[]}"#).is_err());
        assert!(Focus::parse(r#"{"tab":"","command":["nu"]}"#).is_err());
        let focus =
            Focus::parse(r#"{"tab":"A\"I","pane":"p","command":["nu","-c","echo \"hi\""]}"#)
                .unwrap();
        let action = new_tab_action(&focus, Some("/tmp/example".into())).unwrap();
        let Action::NewTab {
            tiled_layout: Some(layout),
            tab_name,
            ..
        } = action
        else {
            panic!("expected a new tab layout");
        };
        let layout = serde_json::to_value(layout).unwrap();
        assert_eq!(tab_name.as_deref(), Some("A\"I"));
        assert_eq!(
            layout["children"][0]["run"]["command"]["args"][1],
            "echo \"hi\""
        );
        assert_eq!(
            layout["children"][0]["run"]["command"]["hold_on_close"],
            false
        );
        assert_eq!(
            layout["children"][0]["run"]["command"]["cwd"],
            "/tmp/example"
        );
        assert_eq!(
            layout["children"][1]["run"]["plugin"]["Alias"]["name"],
            "compact-bar"
        );
    }
}
