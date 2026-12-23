//! A pretend app for tests that need live accessibility answers without a window, a helper process or the
//! accessibility permission.
//!
//! This file defines the few system functions the crate reads and changes other apps through, and the linker
//! prefers these definitions inside the test binary. A node is a real `AXUIElement` whose process id cannot
//! exist, so comparing, retaining and releasing it work as usual. Every other element still reaches the system.

use accessibility_sys::{
    AXError, AXUIElementRef, AXValueCreate, AXValueRef, kAXErrorActionUnsupported,
    kAXErrorIllegalArgument, kAXErrorNoValue, kAXErrorSuccess, kAXValueTypeCGPoint,
    kAXValueTypeCGSize,
};
use core_foundation::{
    array::CFArray,
    base::{CFType, CFTypeRef, TCFType},
    boolean::CFBoolean,
    number::CFNumber,
    string::{CFString, CFStringRef},
};
use core_foundation_sys::{array::CFArrayRef, base::CFIndex};
use core_graphics::geometry::{CGPoint, CGSize};
use std::collections::BTreeMap;
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::AXElement;

/// Real process ids end at 99998.
static NEXT_ID: AtomicI32 = AtomicI32::new(1_500_000);
static NODES: Mutex<BTreeMap<i32, State>> = Mutex::new(BTreeMap::new());

type Hook = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Default)]
struct State {
    attributes: BTreeMap<String, Value>,
    actions: BTreeMap<String, AXError>,
    owner: Option<i32>,
    log: Vec<String>,
    hook: Option<Hook>,
}

#[derive(Clone)]
pub(crate) enum Value {
    Text(String),
    Flag(bool),
    Number(f64),
    Point(f64, f64),
    Size(f64, f64),
    One(Node),
    Many(Vec<Node>),
    Fails(AXError),
    /// One value per read. The last one stays.
    InTurn(Vec<Value>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Node(i32);

impl Node {
    pub(crate) fn new(role: &str) -> Self {
        let node = Self(NEXT_ID.fetch_add(1, Ordering::Relaxed));
        nodes().insert(node.0, State::default());
        node.with("AXRole", Value::Text(role.into()))
    }

    pub(crate) fn with(self, attribute: &str, value: Value) -> Self {
        self.change(|state| state.attributes.insert(attribute.into(), value));
        self
    }

    pub(crate) fn without(self, attribute: &str) -> Self {
        self.change(|state| state.attributes.remove(attribute));
        self
    }

    pub(crate) fn at(self, x: f64, y: f64, width: f64, height: f64) -> Self {
        self.with("AXPosition", Value::Point(x, y))
            .with("AXSize", Value::Size(width, height))
    }

    pub(crate) fn inside(self, parent: Node) -> Self {
        self.with("AXParent", Value::One(parent))
    }

    /// Offers `action`, which answers with `error` each time it is performed.
    pub(crate) fn offering(self, action: &str, error: AXError) -> Self {
        self.change(|state| state.actions.insert(action.into(), error));
        self
    }

    /// The process the node claims to belong to.
    pub(crate) fn owned_by(self, pid: i32) -> Self {
        self.change(|state| state.owner = Some(pid));
        self
    }

    /// Runs after each logged change of this node, with its log line.
    pub(crate) fn reacting(self, hook: impl Fn(&str) + Send + Sync + 'static) -> Self {
        self.change(|state| state.hook = Some(Arc::new(hook)));
        self
    }

    /// What the next read of `attribute` answers.
    fn answer(self, attribute: &str) -> Option<Value> {
        match nodes().get_mut(&self.0)?.attributes.get_mut(attribute)? {
            Value::InTurn(values) if values.len() > 1 => Some(values.remove(0)),
            Value::InTurn(values) => values.first().cloned(),
            value => Some(value.clone()),
        }
    }

    pub(crate) fn number(self, attribute: &str) -> f64 {
        match nodes()[&self.0].attributes.get(attribute) {
            Some(Value::Number(number)) => *number,
            _ => panic!("{attribute} is not a number"),
        }
    }

    pub(crate) fn linked(self, attribute: &str) -> Node {
        match nodes()[&self.0].attributes.get(attribute) {
            Some(Value::One(node)) => *node,
            _ => panic!("{attribute} is not a node"),
        }
    }

    /// Every performed action, written attribute and posted key, in order.
    pub(crate) fn log(self) -> Vec<String> {
        nodes()[&self.0].log.clone()
    }

    /// The process id a key must be posted to for this node to receive it.
    pub(crate) fn pid(self) -> i32 {
        self.0
    }

    pub(crate) fn element(self) -> AXElement {
        super::element_for_pid(self.0)
    }

    fn change<T>(self, change: impl FnOnce(&mut State) -> T) {
        change(nodes().get_mut(&self.0).unwrap());
    }

    fn record(self, line: String) {
        let hook = {
            let mut nodes = nodes();
            let state = nodes.get_mut(&self.0).unwrap();
            state.log.push(line.clone());
            state.hook.clone()
        };
        if let Some(hook) = hook {
            hook(&line);
        }
    }
}

fn nodes() -> MutexGuard<'static, BTreeMap<i32, State>> {
    NODES.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Value {
    fn read(&self) -> Result<CFType, AXError> {
        Ok(match self {
            Self::Text(text) => CFString::new(text).as_CFType(),
            Self::Flag(flag) => CFBoolean::from(*flag).as_CFType(),
            Self::Number(number) => CFNumber::from(*number).as_CFType(),
            Self::Point(x, y) => geometry(kAXValueTypeCGPoint, &CGPoint::new(*x, *y)),
            Self::Size(width, height) => {
                geometry(kAXValueTypeCGSize, &CGSize::new(*width, *height))
            }
            Self::One(node) => retained(*node),
            Self::Many(list) => {
                CFArray::from_CFTypes(&list.iter().copied().map(retained).collect::<Vec<_>>())
                    .as_CFType()
            }
            Self::Fails(error) => return Err(*error),
            Self::InTurn(_) => return Err(kAXErrorNoValue),
        })
    }

    fn written(value: &CFType) -> Self {
        if let Some(number) = value.downcast::<CFNumber>() {
            return Self::Number(number.to_f64().unwrap());
        }
        if let Some(flag) = value.downcast::<CFBoolean>() {
            return Self::Flag(flag.into());
        }
        Self::Text(value.downcast::<CFString>().unwrap().to_string())
    }
}

fn geometry<T>(kind: u32, value: &T) -> CFType {
    unsafe {
        let value: AXValueRef = AXValueCreate(kind, std::ptr::from_ref(value).cast());
        CFType::wrap_under_create_rule(value as CFTypeRef)
    }
}

fn retained(node: Node) -> CFType {
    unsafe { CFType::wrap_under_get_rule(node.element().0 as CFTypeRef) }
}

fn name(value: CFStringRef) -> String {
    unsafe { CFString::wrap_under_get_rule(value) }.to_string()
}

/// The node behind `element`, or `None` for an element of a real app.
fn simulated(element: AXUIElementRef) -> Option<Node> {
    let mut pid = 0;
    let real =
        system::<unsafe extern "C" fn(AXUIElementRef, *mut i32) -> AXError>(c"AXUIElementGetPid");
    let error = unsafe { real(element, &mut pid) };
    (error == kAXErrorSuccess && nodes().contains_key(&pid)).then_some(Node(pid))
}

/// The system function that a definition in this file stands in front of.
fn system<F: Copy>(name: &CStr) -> F {
    let symbol = unsafe { libc::dlsym(libc::RTLD_NEXT, name.as_ptr()) };
    assert!(!symbol.is_null(), "{name:?} is missing");
    assert_eq!(size_of::<F>(), size_of::<*mut c_void>());
    unsafe { std::mem::transmute_copy(&symbol) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> AXError {
    let owner = simulated(element).and_then(|node| nodes()[&node.0].owner);
    if let Some(owner) = owner {
        unsafe { *pid = owner };
        return kAXErrorSuccess;
    }
    let real =
        system::<unsafe extern "C" fn(AXUIElementRef, *mut i32) -> AXError>(c"AXUIElementGetPid");
    unsafe { real(element, pid) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn AXUIElementCopyAttributeValue(
    element: AXUIElementRef,
    attribute: CFStringRef,
    value: *mut CFTypeRef,
) -> AXError {
    let Some(node) = simulated(element) else {
        type Real = unsafe extern "C" fn(AXUIElementRef, CFStringRef, *mut CFTypeRef) -> AXError;
        let real = system::<Real>(c"AXUIElementCopyAttributeValue");
        return unsafe { real(element, attribute, value) };
    };
    let answer = node.answer(&name(attribute));
    match answer.map_or(Err(kAXErrorNoValue), |value| value.read()) {
        Ok(read) => {
            unsafe { *value = read.as_CFTypeRef() };
            std::mem::forget(read);
            kAXErrorSuccess
        }
        Err(error) => error,
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn AXUIElementCopyAttributeValues(
    element: AXUIElementRef,
    attribute: CFStringRef,
    index: CFIndex,
    most: CFIndex,
    values: *mut CFArrayRef,
) -> AXError {
    let Some(node) = simulated(element) else {
        type Real = unsafe extern "C" fn(
            AXUIElementRef,
            CFStringRef,
            CFIndex,
            CFIndex,
            *mut CFArrayRef,
        ) -> AXError;
        let real = system::<Real>(c"AXUIElementCopyAttributeValues");
        return unsafe { real(element, attribute, index, most, values) };
    };
    let list = match node.answer(&name(attribute)) {
        Some(Value::Many(list)) => list,
        Some(Value::Fails(error)) => return error,
        _ => return kAXErrorNoValue,
    };
    let (start, most) = (index as usize, most as usize);
    if start >= list.len() {
        return kAXErrorIllegalArgument;
    }
    let part: Vec<CFType> = list
        .into_iter()
        .skip(start)
        .take(most)
        .map(retained)
        .collect();
    let array = CFArray::from_CFTypes(&part);
    unsafe { *values = array.as_concrete_TypeRef() };
    std::mem::forget(array);
    kAXErrorSuccess
}

#[unsafe(no_mangle)]
unsafe extern "C" fn AXUIElementCopyActionNames(
    element: AXUIElementRef,
    names: *mut CFArrayRef,
) -> AXError {
    let Some(node) = simulated(element) else {
        type Real = unsafe extern "C" fn(AXUIElementRef, *mut CFArrayRef) -> AXError;
        let real = system::<Real>(c"AXUIElementCopyActionNames");
        return unsafe { real(element, names) };
    };
    let offered: Vec<CFString> = nodes()[&node.0]
        .actions
        .keys()
        .map(|action| CFString::new(action))
        .collect();
    let array = CFArray::from_CFTypes(&offered);
    unsafe { *names = array.as_concrete_TypeRef() };
    std::mem::forget(array);
    kAXErrorSuccess
}

#[unsafe(no_mangle)]
unsafe extern "C" fn AXUIElementPerformAction(
    element: AXUIElementRef,
    action: CFStringRef,
) -> AXError {
    let Some(node) = simulated(element) else {
        type Real = unsafe extern "C" fn(AXUIElementRef, CFStringRef) -> AXError;
        let real = system::<Real>(c"AXUIElementPerformAction");
        return unsafe { real(element, action) };
    };
    let action = name(action);
    let answer = nodes()[&node.0].actions.get(&action).copied();
    node.record(action);
    answer.unwrap_or(kAXErrorActionUnsupported)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn AXUIElementSetAttributeValue(
    element: AXUIElementRef,
    attribute: CFStringRef,
    value: CFTypeRef,
) -> AXError {
    let Some(node) = simulated(element) else {
        type Real = unsafe extern "C" fn(AXUIElementRef, CFStringRef, CFTypeRef) -> AXError;
        let real = system::<Real>(c"AXUIElementSetAttributeValue");
        return unsafe { real(element, attribute, value) };
    };
    let attribute = name(attribute);
    let value = Value::written(&unsafe { CFType::wrap_under_get_rule(value) });
    let _ = node.with(&attribute, value);
    node.record(format!("set {attribute}"));
    kAXErrorSuccess
}

#[unsafe(no_mangle)]
unsafe extern "C" fn CGEventPostToPid(pid: i32, event: *mut c_void) {
    if !nodes().contains_key(&pid) {
        let real = system::<unsafe extern "C" fn(i32, *mut c_void)>(c"CGEventPostToPid");
        return unsafe { real(pid, event) };
    }
    let kind = system::<unsafe extern "C" fn(*mut c_void) -> u32>(c"CGEventGetType");
    Node(pid).record(match unsafe { kind(event) } {
        10 => "key down".into(),
        11 => "key up".into(),
        other => format!("event {other}"),
    });
}

#[test]
fn nodes_answer_and_a_dead_process_still_reaches_the_system() {
    let deadline = agent_desktop_core::Deadline::after(2_000).unwrap();
    let parent = Node::new("AXWindow").with("AXChildren", Value::Many(Vec::new()));
    let node = Node::new("AXButton").inside(parent).at(1.0, 2.0, 3.0, 4.0);
    let instant = super::locator_deadline::from_operation(deadline).unwrap();
    let read = |element: &AXElement| super::surface_read::string(element, "AXRole", instant);

    assert_eq!(read(&node.element()).unwrap().as_deref(), Some("AXButton"));
    assert!(read(&super::element_for_pid(999_983)).is_err());
    let found = super::surface_read::element(&node.element(), "AXParent", instant).unwrap();
    assert!(super::same_element(&found.unwrap(), &parent.element()));
    let bounds = super::element_bounds::read_bounds_with_deadline(&node.element(), instant);
    assert_eq!(bounds.unwrap().unwrap().height, 4.0);
}
