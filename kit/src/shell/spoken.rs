//! What a screen reader gets: the names of the things on the screen, and what
//! they do.

use crate::node::{Named, Role};
use crate::shell::Said;
use accesskit::{Action, ActionRequest, Node, NodeId, Rect, Role as Kind, Toggled, TreeId, TreeInfo, TreeUpdate};
use accesskit_winit::{Event, WindowEvent as Asked};

const WINDOW: NodeId = NodeId(0);

impl<N> From<Event> for Said<N> {
    fn from(event: Event) -> Self {
        match event.window_event {
            Asked::ActionRequested(ActionRequest { action: Action::Click | Action::Focus, target_node, .. }) => {
                Said::Chosen(target_node.0)
            }
            Asked::InitialTreeRequested => Said::Read,
            _ => Said::Nothing,
        }
    }
}

pub fn tree(title: &str, named: &[Named], focus: Option<u64>, scale: f32) -> TreeUpdate {
    let mut window = Node::new(Kind::Window);
    window.set_label(title);
    let mut nodes: Vec<(NodeId, Node)> = Vec::with_capacity(named.len() + 1);
    for thing in named.iter().filter(|n| n.seen && !n.name.is_empty()) {
        let id = NodeId(thing.id);
        if id == WINDOW || nodes.iter().any(|(other, _)| *other == id) {
            continue;
        }
        let mut node = Node::new(match thing.role {
            Role::Button | Role::Switch(_) => Kind::Button,
            Role::Heading => Kind::Heading,
            Role::Field => Kind::TextInput,
            Role::Row => Kind::ListItem,
            Role::Picture => Kind::Image,
            Role::Mail => Kind::Document,
            Role::Words | Role::None => Kind::Label,
        });
        match thing.role {
            Role::Words | Role::Mail => node.set_value(thing.name.to_string()),
            _ => node.set_label(thing.name.to_string()),
        }
        if let Role::Switch(on) = thing.role {
            node.set_toggled(if on { Toggled::True } else { Toggled::False });
        }
        if !matches!(thing.role, Role::Words | Role::Heading | Role::Mail | Role::Picture) {
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
        }
        let [l, t, r, b] = thing.at.map(|v| f64::from(v * scale));
        node.set_bounds(Rect::new(l, t, r, b));
        nodes.push((id, node));
    }
    window.set_children(nodes.iter().map(|(id, _)| *id).collect::<Vec<_>>());
    let focus = focus.map(NodeId).filter(|id| nodes.iter().any(|(other, _)| other == id)).unwrap_or(WINDOW);
    nodes.push((WINDOW, window));
    TreeUpdate { nodes, tree: Some(TreeInfo::new(WINDOW)), tree_id: TreeId::ROOT, focus }
}
