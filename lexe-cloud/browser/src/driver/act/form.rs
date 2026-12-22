//! What Enter in a field presses, by the HTML standard's rules, read from a
//! DOM tree as the browser describes it, with no script run: the default
//! button of the field's form, which is the form's first submit button in
//! tree order.

use std::collections::HashMap;

use serde_json::value::RawValue;

use crate::cdp::dom::{BackendNodeId, TreeNode};

/// The types of `input` for which Enter presses the field itself, not its
/// form's default button.
const PRESSED_ITSELF: [&str; 6] =
    ["button", "color", "file", "image", "reset", "submit"];

/// The type of an element `tag` of `attributes`, in lower case, if it is an
/// `input`: `text` if it has none. A type the browser doesn't know is a text
/// field's, as the browser takes it.
pub(super) fn input_type(tag: &str, attributes: &[String]) -> Option<String> {
    if !tag.eq_ignore_ascii_case("input") {
        return None;
    }
    let kind = attribute(attributes, "type").unwrap_or("text");
    Some(kind.to_ascii_lowercase())
}

/// Whether Enter in an `input` of type `kind` presses its form's default
/// button.
pub(super) fn submits(kind: &str) -> bool {
    !PRESSED_ITSELF.contains(&kind)
}

/// The default button of the form of `field` in the DOM `tree`, a
/// [`TreeNode`] and all under it. `None` if `field` isn't in the tree, has
/// no form, or its form has no submit button. The forms and buttons of
/// frames' documents, templates and the browser's own shadow roots are left
/// out, as their documents are others.
pub(super) fn default_button(
    tree: &RawValue,
    field: BackendNodeId,
) -> Result<Option<BackendNodeId>, serde_json::Error> {
    let walk = Walk::new(tree, field)?;
    let Some(owner) = walk.field.as_ref().and_then(|field| walk.owner(field))
    else {
        return Ok(None);
    };
    let mut buttons = walk.buttons.iter();
    let button = buttons.find(|button| walk.owner(button) == Some(owner));
    Ok(button.map(|button| button.node))
}

/// The value of attribute `name` of `attributes`, as name and value in turn.
fn attribute<'a>(attributes: &'a [String], name: &str) -> Option<&'a str> {
    let mut pairs = attributes.chunks(2);
    let pair = pairs.find(|pair| pair[0].eq_ignore_ascii_case(name))?;
    pair.get(1).map(String::as_str)
}

/// Whether an element `tag` of `attributes` is a submit button.
fn is_submit_button(tag: &str, attributes: &[String]) -> bool {
    let kind = attribute(attributes, "type");
    if tag.eq_ignore_ascii_case("button") {
        // A missing type and one the browser doesn't know are submit.
        let other = ["button", "reset"];
        !kind.is_some_and(|kind| {
            other.iter().any(|other| kind.eq_ignore_ascii_case(other))
        })
    } else if tag.eq_ignore_ascii_case("input") {
        let submits = ["image", "submit"];
        kind.is_some_and(|kind| {
            submits
                .iter()
                .any(|submit| kind.eq_ignore_ascii_case(submit))
        })
    } else {
        false
    }
}

/// What a walk of a DOM tree found of a field and the submit buttons.
struct Walk {
    /// The field, if the walk met it.
    field: Option<Associated>,
    /// The submit buttons, in tree order.
    buttons: Vec<Associated>,
    /// The form, by number, of each id's first element in each tree, by
    /// number, if that element is a form.
    ids: HashMap<(usize, String), Option<usize>>,
}

/// An element of a walk, as its form is found.
struct Associated {
    node: BackendNodeId,
    /// Its tree, by number: its document or a shadow root.
    tree: usize,
    /// Its `form` attribute, which names its form by id.
    form: Option<String>,
    /// Its nearest form among its ancestors in its tree, by number.
    ancestor: Option<usize>,
}

impl Walk {
    /// Walks `tree`, in tree order, without recursing, for `field`.
    fn new(
        tree: &RawValue,
        field: BackendNodeId,
    ) -> Result<Self, serde_json::Error> {
        let mut walk = Self {
            field: None,
            buttons: Vec::new(),
            ids: HashMap::new(),
        };
        let (mut trees, mut forms) = (0, 0);
        // Each node to walk, with its tree and its nearest form above it
        // there. Its children are pushed last first, so that each pops in
        // tree order, and its shadow roots, trees of their own, before them.
        let mut stack = vec![(tree, 0, None)];
        while let Some((raw, tree, ancestor)) = stack.pop() {
            let node = serde_json::from_str::<TreeNode>(raw.get())?;
            let (tree, ancestor) = match node.node_type {
                // A document or a shadow root begins a tree.
                9 | 11 => {
                    let kind = node.shadow_root_type.as_deref();
                    if kind == Some("user-agent") {
                        continue;
                    }
                    trees += 1;
                    (trees, None)
                }
                1 => {
                    let tag = &node.node_name;
                    let associated = || Associated {
                        node: node.backend_node_id,
                        tree,
                        form: attribute(&node.attributes, "form")
                            .map(str::to_owned),
                        ancestor,
                    };
                    let id = attribute(&node.attributes, "id")
                        .filter(|id| !id.is_empty());
                    let is_form = tag.eq_ignore_ascii_case("form");
                    if let Some(id) = id {
                        let key = (tree, id.to_owned());
                        walk.ids.entry(key).or_insert(is_form.then_some(forms));
                    }
                    if node.backend_node_id == field {
                        walk.field = Some(associated());
                    }
                    if is_submit_button(tag, &node.attributes) {
                        walk.buttons.push(associated());
                    }
                    match is_form {
                        true => {
                            forms += 1;
                            (tree, Some(forms - 1))
                        }
                        false => (tree, ancestor),
                    }
                }
                _ => (tree, ancestor),
            };
            let shadows = node.shadow_roots.iter();
            stack.extend(shadows.map(|shadow| (*shadow, tree, None)));
            let children = node.children.iter().rev();
            stack.extend(children.map(|child| (*child, tree, ancestor)));
        }
        Ok(walk)
    }

    /// The form of `element`, by number: the one its `form` attribute names,
    /// if it has one, else its nearest form above it.
    fn owner(&self, element: &Associated) -> Option<usize> {
        match &element.form {
            Some(id) => {
                let key = (element.tree, id.clone());
                self.ids.get(&key).copied().flatten()
            }
            None => element.ancestor,
        }
    }
}

#[cfg(test)]
mod test {
    use serde_json::{Value, json};

    use super::*;

    /// Element `id`, `tag`, of `attributes`, over `children`.
    fn element(
        id: i64,
        tag: &str,
        attributes: &[&str],
        children: &[Value],
    ) -> Value {
        json!({
            "backendNodeId": id,
            "nodeType": 1,
            "nodeName": tag,
            "attributes": attributes,
            "children": children,
        })
    }

    /// A document over `children`.
    fn document(children: &[Value]) -> Value {
        json!({
            "backendNodeId": 1,
            "nodeType": 9,
            "nodeName": "#document",
            "children": children,
        })
    }

    /// The default button of field `field` in `tree`.
    fn button(tree: &Value, field: i64) -> Option<i64> {
        let raw = RawValue::from_string(tree.to_string()).unwrap();
        let button = default_button(&raw, BackendNodeId(field)).unwrap();
        button.map(|button| button.0)
    }

    #[test]
    fn the_default_button_is_the_forms_first_submit_button() {
        let field = element(3, "INPUT", &[], &[]);
        let reset = element(4, "BUTTON", &["type", "reset"], &[]);
        let plain = element(5, "INPUT", &["type", "Button"], &[]);
        let submit = element(6, "BUTTON", &["type", "nonsense"], &[]);
        let after = element(7, "INPUT", &["type", "submit"], &[]);
        let div = element(8, "DIV", &[], &[submit]);
        let form = element(2, "FORM", &[], &[field, reset, plain, div, after]);
        assert_eq!(button(&document(&[form]), 3), Some(6));
    }

    #[test]
    fn a_field_without_a_form_or_a_form_without_a_button_has_none() {
        let field = element(3, "INPUT", &[], &[]);
        let submit = element(4, "BUTTON", &[], &[]);
        assert_eq!(button(&document(&[field.clone(), submit]), 3), None);

        let plain = element(4, "BUTTON", &["type", "button"], &[]);
        let form = element(2, "FORM", &[], &[field, plain]);
        assert_eq!(button(&document(&[form]), 3), None);
        assert_eq!(button(&document(&[]), 3), None);
    }

    #[test]
    fn the_form_attribute_names_the_form() {
        // The field's form is named, and a button outside it joins it.
        let field = element(3, "INPUT", &["form", "pay"], &[]);
        let inner = element(4, "BUTTON", &[], &[]);
        let search = element(2, "FORM", &[], &[field.clone(), inner]);
        let pay = element(5, "FORM", &["id", "pay"], &[]);
        let outer = element(6, "BUTTON", &["form", "pay"], &[]);
        let page = document(&[search, pay, outer]);
        assert_eq!(button(&page, 3), Some(6));

        // A name whose first element isn't a form names no form.
        let div = element(7, "DIV", &["id", "pay"], &[]);
        let inner = element(4, "BUTTON", &[], &[]);
        let search = element(2, "FORM", &[], &[field, inner]);
        let pay = element(5, "FORM", &["id", "pay"], &[]);
        let outer = element(6, "BUTTON", &["form", "pay"], &[]);
        assert_eq!(button(&document(&[div, search, pay, outer]), 3), None);
    }

    #[test]
    fn a_shadow_tree_has_forms_of_its_own() {
        // A field in a shadow root takes no form outside it.
        let inner = element(4, "INPUT", &[], &[]);
        let shadow = json!({
            "backendNodeId": 3, "nodeType": 11,
            "nodeName": "#document-fragment", "shadowRootType": "open",
            "children": [inner],
        });
        // The browser's own shadow roots and frames' documents are others.
        let user_agent = json!({
            "backendNodeId": 6, "nodeType": 11,
            "nodeName": "#document-fragment", "shadowRootType": "user-agent",
            "children": [element(7, "BUTTON", &[], &[])],
        });
        let host = json!({
            "backendNodeId": 5, "nodeType": 1, "nodeName": "DIV",
            "shadowRoots": [shadow, user_agent],
        });
        let frame = json!({
            "backendNodeId": 9, "nodeType": 1, "nodeName": "IFRAME",
            "contentDocument": document(&[element(10, "BUTTON", &[], &[])]),
        });
        let field = element(11, "INPUT", &[], &[]);
        let outer = element(8, "BUTTON", &[], &[]);
        let form = element(2, "FORM", &[], &[field, host, frame, outer]);
        let page = document(&[form]);
        assert_eq!(button(&page, 4), None);
        assert_eq!(button(&page, 11), Some(8));
    }

    #[test]
    fn a_deep_tree_is_walked_whole() {
        let mut tree = element(3, "INPUT", &[], &[]);
        for id in 10..510 {
            tree = element(id, "DIV", &[], &[tree]);
        }
        let submit = element(4, "BUTTON", &[], &[]);
        let form = element(2, "FORM", &[], &[tree, submit]);
        assert_eq!(button(&document(&[form]), 3), Some(4));
    }

    #[test]
    fn enter_presses_a_buttons_input_itself() {
        let kind = |attributes: &[&str]| {
            let attributes = attributes.iter().map(|a| a.to_string());
            input_type("INPUT", &attributes.collect::<Vec<_>>())
        };
        assert_eq!(kind(&[]).as_deref(), Some("text"));
        assert_eq!(kind(&["TYPE", "Email"]).as_deref(), Some("email"));
        assert_eq!(input_type("TEXTAREA", &[]), None);
        assert!(submits("text") && submits("nonsense") && submits("checkbox"));
        assert!(!submits("submit") && !submits("file") && !submits("button"));
    }
}
