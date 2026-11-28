//! Windows toast XML for a synced notification, and reading back what was pressed.
//! Pure string work, tested without a desktop session.
//!
//! Layout (Windows allows at most five buttons and five inputs):
//!
//! - title, text, and an attribution line "App · Device";
//! - for the first action that takes text: a reply box with a Send button next to it;
//! - the other plain actions, up to three;
//! - a Dismiss button (not for a text from the phone, whose notification offers Mark as read and Open).
//!
//! Every button activates in the foreground, which on an unpackaged app raises the toast's own
//! `Activated` event while the app runs. The `arguments` say which button it was.

use super::{Presented, SinkEvent};

/// The id of the reply box, read back from the activation's user input.
pub const REPLY_INPUT: &str = "reply";
/// The action id the Dismiss button reports.
pub const DISMISS: &str = "__dismiss";
const MAX_PLAIN_ACTIONS: usize = 3;

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Control characters are not allowed in XML 1.0, apart from tab and line breaks.
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// Percent-encodes everything but ASCII letters, digits and `-_.~`.
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(Ok(v)) = s.get(i + 1..i + 3).map(|h| u8::from_str_radix(h, 16)) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The `arguments` of a button.
pub fn action_arguments(action_id: &str) -> String {
    format!("act=action;id={}", encode(action_id))
}

/// Builds the toast XML.
pub fn toast_xml(n: &Presented) -> String {
    let mut xml = String::from("<toast launch=\"act=open\" activationType=\"foreground\">");
    xml.push_str("<visual><binding template=\"ToastGeneric\">");
    if let Some(icon) = &n.icon_path {
        let uri = format!("file:///{}", icon.to_string_lossy().replace('\\', "/"));
        xml.push_str(&format!("<image placement=\"appLogoOverride\" hint-crop=\"circle\" src=\"{}\"/>", escape(&uri)));
    }
    let title = if n.title.trim().is_empty() { &n.app_name } else { &n.title };
    xml.push_str(&format!("<text hint-maxLines=\"1\">{}</text>", escape(title)));
    if !n.text.trim().is_empty() {
        xml.push_str(&format!("<text>{}</text>", escape(&n.text)));
    }
    let attribution = match (n.app_name.trim(), n.device_name.trim()) {
        ("", d) => d.to_string(),
        (a, "") => a.to_string(),
        (a, d) => format!("{a} · {d}"),
    };
    if !attribution.is_empty() {
        xml.push_str(&format!("<text placement=\"attribution\">{}</text>", escape(&attribution)));
    }
    xml.push_str("</binding></visual><actions>");

    if let Some(reply) = n.actions.iter().find(|a| a.input) {
        xml.push_str(&format!(
            "<input id=\"{REPLY_INPUT}\" type=\"text\" placeHolderContent=\"{}\"/>",
            escape(&format!("{}…", reply.label))
        ));
        xml.push_str(&format!(
            "<action content=\"Send\" arguments=\"{}\" hint-inputId=\"{REPLY_INPUT}\" activationType=\"foreground\"/>",
            escape(&action_arguments(&reply.id))
        ));
    }
    for a in n.actions.iter().filter(|a| !a.input).take(MAX_PLAIN_ACTIONS) {
        xml.push_str(&format!(
            "<action content=\"{}\" arguments=\"{}\" activationType=\"foreground\"/>",
            escape(&a.label),
            escape(&action_arguments(&a.id))
        ));
    }
    if n.dismiss {
        xml.push_str(&format!(
            "<action content=\"Dismiss\" arguments=\"{}\" activationType=\"foreground\"/>",
            escape(&action_arguments(DISMISS))
        ));
    }
    xml.push_str("</actions></toast>");
    xml
}

/// Turns an activation into what the user did. `reply` is the text typed into the reply box.
pub fn activation_event(id: &str, arguments: &str, reply: Option<String>) -> SinkEvent {
    let mut act = "";
    let mut action_id = String::new();
    for part in arguments.split(';') {
        if let Some(v) = part.strip_prefix("act=") {
            act = v;
        } else if let Some(v) = part.strip_prefix("id=") {
            action_id = decode(v);
        }
    }
    match act {
        "action" if action_id == DISMISS => SinkEvent::Dismissed { id: id.to_string() },
        "action" => SinkEvent::Action {
            id: id.to_string(),
            action_id,
            text: reply.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()),
        },
        _ => SinkEvent::Opened { id: id.to_string() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::notify::PresentedAction;

    fn item(actions: Vec<PresentedAction>) -> Presented {
        Presented {
            id: "abc".into(),
            title: "Sam <Carter>".into(),
            text: "Fish & chips at 8?".into(),
            app_name: "WhatsApp".into(),
            device_name: "Pixel phone".into(),
            actions,
            icon_path: None,
            dismiss: true,
        }
    }

    fn act(id: &str, label: &str, input: bool) -> PresentedAction {
        PresentedAction { id: id.into(), label: label.into(), input }
    }

    #[test]
    fn escapes_text_and_names_the_source() {
        let xml = toast_xml(&item(vec![]));
        assert!(xml.contains("<text hint-maxLines=\"1\">Sam &lt;Carter&gt;</text>"));
        assert!(xml.contains("<text>Fish &amp; chips at 8?</text>"));
        assert!(xml.contains("placement=\"attribution\">WhatsApp · Pixel phone</text>"));
        assert!(!xml.contains("<input"));
        assert!(xml.contains("content=\"Dismiss\""));
    }

    #[test]
    fn puts_a_reply_box_next_to_send_for_the_first_input_action() {
        let xml = toast_xml(&item(vec![act("reply", "Reply", true), act("read", "Mark as read", false)]));
        assert!(xml.contains("<input id=\"reply\" type=\"text\" placeHolderContent=\"Reply…\"/>"));
        assert!(xml.contains("content=\"Send\" arguments=\"act=action;id=reply\" hint-inputId=\"reply\""));
        assert!(xml.contains("content=\"Mark as read\""));
        assert_eq!(xml.matches("<input").count(), 1);
    }

    #[test]
    fn keeps_within_the_button_limit() {
        let many: Vec<_> = (0..8).map(|i| act(&format!("a{i}"), &format!("Action {i}"), false)).collect();
        let xml = toast_xml(&item(many));
        // Three plain actions plus Dismiss.
        assert_eq!(xml.matches("<action ").count(), 4);
    }

    #[test]
    fn drops_control_characters() {
        assert_eq!(escape("a\u{1}b\nc"), "ab\nc");
    }

    #[test]
    fn reads_back_buttons_replies_and_dismissal() {
        let args = action_arguments("action_0;weird=id");
        assert_eq!(
            activation_event("t", &args, Some("  On my way ".into())),
            SinkEvent::Action { id: "t".into(), action_id: "action_0;weird=id".into(), text: Some("On my way".into()) }
        );
        assert_eq!(activation_event("t", &action_arguments(DISMISS), None), SinkEvent::Dismissed { id: "t".into() });
        assert_eq!(activation_event("t", "act=open", None), SinkEvent::Opened { id: "t".into() });
        assert_eq!(
            activation_event("t", &action_arguments("read"), Some("   ".into())),
            SinkEvent::Action { id: "t".into(), action_id: "read".into(), text: None }
        );
    }

    #[test]
    fn falls_back_to_the_app_name_without_a_title() {
        let mut n = item(vec![]);
        n.title = " ".into();
        n.text = String::new();
        let xml = toast_xml(&n);
        assert!(xml.contains("<text hint-maxLines=\"1\">WhatsApp</text>"));
        assert_eq!(xml.matches("<text").count(), 2); // title and attribution
    }
}
