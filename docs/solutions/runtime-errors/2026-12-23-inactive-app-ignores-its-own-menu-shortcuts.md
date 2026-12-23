---
module: agent-desktop
date: 2026-12-23
problem_type: runtime_error
tags: [macos, headless, keyboard, menus, windows, reliability]
---

# An inactive app ignores its own menu shortcuts

## The false success

A headless `press cmd+s` posted the key events to the target process and reported delivery, but nothing was saved. AppKit resolves a Command or Control shortcut through the menus, and an inactive app does not run them. The same app greys out its menu items while it is inactive, so a click on a usable item was refused as disabled.

## The fix

`crates/macos/src/system/background_activation.rs` posts the AppKit activation event to the one target process, waits until that app reports itself active, delivers the action and posts the matching deactivation event. The window server is not involved, so the front app, the pointer and the keyboard focus do not change.

AppKit revalidates menu items about once per second. The activation is therefore repeated for a bounded time until the item reads enabled, and an item that stays disabled is refused with `menu_item_disabled` before anything is pressed.

## An alert's shadow is a window

An alert owns a second visible window that draws only its shadow and has no accessibility element. Window selection could pick it and report that the app had no readable window. Selection now prefers windows that accessibility can read.

## Window titles need no Screen Recording permission

Core Graphics leaves out titles without that permission, and every window was then listed under its app name. The accessibility title of the same window id fills the gap within a bounded time.
