//! PortaCap: hardware keyboard keys as GPUI keystrokes.
//!
//! UIKit reports a key on a hardware keyboard (Magic Keyboard, Smart Keyboard, Bluetooth) as a
//! `UIPress` with a `UIKey` to the first responder. Upstream GPUI for iOS reads keys only
//! through its hidden text field, so key bindings never fire without a focused text input.
//! This turns a `UIKey` into the keystroke GPUI's macOS backend would produce for the same key.

use gpui::{Keystroke, Modifiers};
use objc2_ui_kit::{UIKey, UIKeyModifierFlags, UIKeyboardHIDUsage};

/// The keystroke for `key`, or `None` for a key GPUI has no name for (a lone modifier).
pub(crate) fn keystroke_for(key: &UIKey) -> Option<Keystroke> {
    let flags = key.modifierFlags();
    let modifiers = modifiers_from(flags);
    let name = special_key_name(key.keyCode())
        .map(str::to_string)
        .or_else(|| printable_key_name(&key.charactersIgnoringModifiers().to_string()))?;
    // Like macOS: no typed character while Command or Control is held.
    let typed = key.characters().to_string();
    let key_char = (!modifiers.platform && !modifiers.control && !typed.is_empty()
        && !typed.chars().any(char::is_control))
    .then_some(typed);
    Some(Keystroke { modifiers, key: name, key_char })
}

/// GPUI's modifier set for UIKit's flags.
fn modifiers_from(flags: UIKeyModifierFlags) -> Modifiers {
    Modifiers {
        control: flags.contains(UIKeyModifierFlags::Control),
        alt: flags.contains(UIKeyModifierFlags::Alternate),
        shift: flags.contains(UIKeyModifierFlags::Shift),
        platform: flags.contains(UIKeyModifierFlags::Command),
        function: false,
    }
}

/// GPUI's name for a key that types no character of its own.
fn special_key_name(code: UIKeyboardHIDUsage) -> Option<&'static str> {
    let name = match code {
        UIKeyboardHIDUsage::KeyboardReturnOrEnter => "enter",
        UIKeyboardHIDUsage::KeyboardEscape => "escape",
        UIKeyboardHIDUsage::KeyboardDeleteOrBackspace => "backspace",
        UIKeyboardHIDUsage::KeyboardTab => "tab",
        UIKeyboardHIDUsage::KeyboardSpacebar => "space",
        UIKeyboardHIDUsage::KeyboardHome => "home",
        UIKeyboardHIDUsage::KeyboardEnd => "end",
        UIKeyboardHIDUsage::KeyboardPageUp => "pageup",
        UIKeyboardHIDUsage::KeyboardPageDown => "pagedown",
        UIKeyboardHIDUsage::KeyboardDeleteForward => "delete",
        UIKeyboardHIDUsage::KeyboardRightArrow => "right",
        UIKeyboardHIDUsage::KeyboardLeftArrow => "left",
        UIKeyboardHIDUsage::KeyboardDownArrow => "down",
        UIKeyboardHIDUsage::KeyboardUpArrow => "up",
        _ => return function_key_name(code),
    };
    Some(name)
}

/// "f1" to "f12".
fn function_key_name(code: UIKeyboardHIDUsage) -> Option<&'static str> {
    const NAMES: [&str; 12] =
        ["f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12"];
    let first = UIKeyboardHIDUsage::KeyboardF1.0;
    let index = usize::try_from(code.0.checked_sub(first)?).ok()?;
    NAMES.get(index).copied()
}

/// The key's character, lower case, as GPUI names printable keys ("a", ",", "1").
fn printable_key_name(characters: &str) -> Option<String> {
    let mut chars = characters.chars();
    let first = chars.next()?;
    if chars.next().is_some() || first.is_control() {
        return None;
    }
    Some(first.to_lowercase().collect())
}
